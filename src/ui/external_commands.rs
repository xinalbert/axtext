//! Resolve editor context and run a user-configured program off the UI thread.

use super::App;
use crate::cmd::{Cmd, Item, PanelKind};
use crate::prefs::external_commands::{expand, Definition};
use egui::{os::OperatingSystem, Context};
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::time::Duration;

const OUTPUT_BATCH: usize = 64;
const OUTPUT_LINE_BYTES: usize = 4096;

impl App {
    pub(crate) fn show_output(&mut self) {
        self.search.clear();
        self.panel = PanelKind::Output;
        self.panel_open = true;
        self.settings.panel_visible = true;
    }

    pub(crate) fn external_command_items(&self, os: OperatingSystem) -> Vec<Item> {
        let file = self.buf().and_then(|buffer| buffer.path.as_deref());
        self.settings
            .external_commands
            .iter()
            .filter(|definition| definition.matches_file(file))
            .map(|definition| Item {
                label: definition.name.clone(),
                title: None,
                detail: definition
                    .binding
                    .filter(|key| self.settings.key_bindings.command_at(*key).is_none())
                    .map_or_else(|| definition.command.clone(), |key| key.display(os)),
                cmd: Cmd::LaunchExternalCommand(definition.name.clone()),
            })
            .collect()
    }

    pub(crate) fn external_command_running(&self) -> bool {
        self.external_command.is_some()
    }

    pub(crate) fn launch_external_command(&mut self, name: &str, ctx: &Context) {
        if self.external_command_running() {
            self.set_message("external-busy");
            return;
        }
        let Some(definition) = self.settings.external_commands.get(name) else {
            return;
        };
        let file = self.buf().and_then(|buffer| buffer.path.as_deref());
        if !definition.matches_file(file) {
            self.set_message("external-no-matches");
            return;
        }
        let project = file
            .and_then(|file| {
                self.folders
                    .iter()
                    .filter(|root| file.starts_with(root))
                    .max_by_key(|root| root.components().count())
            })
            .or_else(|| match self.folders.as_slice() {
                [root] => Some(root),
                _ => None,
            });
        let command = match prepare(definition, file, project.map(|root| root.as_path())) {
            Ok(command) => command,
            Err(token) => {
                let message = self.locale.with(
                    "external-missing-path",
                    [("variable", format!("${{{token}}}").into())],
                );
                self.set_status(&message);
                return;
            }
        };
        self.show_output();
        self.log_line(&self.locale.with("external-start", [("name", name.into())]));
        match Job::start(name, command, ctx.clone()) {
            Ok(job) => self.external_command = Some(job),
            Err(error) => self.log_external_failure(name, error),
        }
    }

    pub(crate) fn stop_external_command(&mut self) {
        if let Some(stop) = self
            .external_command
            .as_mut()
            .and_then(|job| job.stop.take())
        {
            let _ = stop.send(());
        }
    }

    pub(super) fn poll_external_command(&mut self, ctx: &Context) {
        for _ in 0..OUTPUT_BATCH {
            let Some(job) = self.external_command.as_ref() else {
                return;
            };
            match job.events.try_recv() {
                Ok(Event::Line(stream, line)) => match stream {
                    Stream::Output => self.log_line(&line),
                    Stream::Error => self.log_line(&format!("[stderr] {line}")),
                },
                Ok(Event::Finished(result)) => {
                    let job = self.external_command.take().unwrap();
                    match result {
                        Ok((status, stopped)) => {
                            let message = if stopped {
                                "external-stopped"
                            } else {
                                "external-exit"
                            };
                            self.log_line(
                                &self.locale.with(
                                    message,
                                    [
                                        ("name", job.name.as_str().into()),
                                        (
                                            "status",
                                            status
                                                .code()
                                                .map_or_else(
                                                    || status.to_string(),
                                                    |code| code.to_string(),
                                                )
                                                .into(),
                                        ),
                                    ],
                                ),
                            );
                        }
                        Err(error) => self.log_external_failure(&job.name, error),
                    }
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let job = self.external_command.take().unwrap();
                    self.log_line(&self.locale.with(
                        "external-worker-ended",
                        [("name", job.name.as_str().into())],
                    ));
                    return;
                }
            }
        }
        ctx.request_repaint();
    }

    fn log_external_failure(&mut self, name: &str, error: io::Error) {
        self.log_line(&self.locale.with(
            "external-failed",
            [("name", name.into()), ("error", error.to_string().into())],
        ));
    }
}

fn prepare(
    definition: &Definition,
    file: Option<&Path>,
    project: Option<&Path>,
) -> Result<Command, String> {
    let file_dir = file.and_then(Path::parent);
    let substitute = |value: &str| {
        expand(value, |variable| match variable {
            "file" => file,
            "file_dir" => file_dir,
            "project_dir" => project,
            _ => None,
        })
    };
    let mut command = Command::new(&definition.command);
    for arg in &definition.args {
        command.arg(substitute(arg)?);
    }
    let base = file_dir.or(project);
    match &definition.cwd {
        Some(cwd) => {
            let cwd = substitute(cwd)?;
            command.current_dir(base.map_or_else(|| cwd.clone().into(), |base| base.join(&cwd)));
        }
        None => {
            if let Some(base) = base {
                command.current_dir(base);
            }
        }
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(command)
}

pub(super) struct Job {
    name: String,
    events: Receiver<Event>,
    stop: Option<Sender<()>>,
}

#[derive(Clone, Copy)]
enum Stream {
    Output,
    Error,
}

enum Event {
    Line(Stream, String),
    Finished(io::Result<(ExitStatus, bool)>),
}

impl Job {
    fn start(name: &str, mut command: Command, ctx: Context) -> io::Result<Self> {
        let (send, events) = mpsc::sync_channel(OUTPUT_BATCH);
        let (stop, cancelled) = mpsc::channel();
        let viewport = ctx.viewport_id();
        std::thread::Builder::new()
            .name("axtext external command".into())
            .spawn(move || {
                let wake = move || ctx.request_repaint_of(viewport);
                let result = command.spawn().and_then(|mut child| {
                    let result = capture(&mut child, &cancelled, &send, &wake);
                    if result.is_err() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    result
                });
                let _ = send.send(Event::Finished(result));
                wake();
            })?;
        Ok(Self {
            name: name.to_owned(),
            events,
            stop: Some(stop),
        })
    }
}

fn capture(
    child: &mut Child,
    cancelled: &Receiver<()>,
    send: &SyncSender<Event>,
    wake: &(impl Fn() + Clone + Send + 'static),
) -> io::Result<(ExitStatus, bool)> {
    let stdout = stream_output(
        child.stdout.take().expect("piped stdout"),
        Stream::Output,
        send,
        wake,
    )?;
    let stderr = stream_output(
        child.stderr.take().expect("piped stderr"),
        Stream::Error,
        send,
        wake,
    )?;
    let (status, stopped) = wait_for_child(child, cancelled)?;
    if stopped {
        return Ok((status, true));
    }
    // A descendant may still hold the pipes. Stop can end the capture even
    // when the original child has already exited.
    while !stdout.is_finished() || !stderr.is_finished() {
        if cancelled.recv_timeout(Duration::from_millis(40)) != Err(mpsc::RecvTimeoutError::Timeout)
        {
            return Ok((status, true));
        }
    }
    Ok((status, false))
}

fn stream_output(
    pipe: impl Read + Send + 'static,
    stream: Stream,
    send: &SyncSender<Event>,
    wake: &(impl Fn() + Clone + Send + 'static),
) -> io::Result<std::thread::JoinHandle<()>> {
    let send = send.clone();
    let wake = wake.clone();
    std::thread::Builder::new()
        .name("axtext command output".into())
        .spawn(move || read_output(pipe, stream, &send, &wake))
}

fn wait_for_child(child: &mut Child, cancelled: &Receiver<()>) -> io::Result<(ExitStatus, bool)> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok((status, false));
        }
        if cancelled.recv_timeout(Duration::from_millis(40)) != Err(mpsc::RecvTimeoutError::Timeout)
        {
            let killed = child.kill();
            if let Some(status) = child.try_wait()? {
                return Ok((status, killed.is_ok()));
            }
            killed?;
            return child.wait().map(|status| (status, true));
        }
    }
}

fn read_output(pipe: impl Read, stream: Stream, send: &SyncSender<Event>, wake: &impl Fn()) {
    let mut reader = BufReader::new(pipe);
    let mut line = Vec::new();
    let mut truncated = false;
    let emit = |line: &[u8], truncated| {
        let mut text =
            String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned();
        if truncated {
            text.push('…');
        }
        let sent = send.send(Event::Line(stream, text)).is_ok();
        wake();
        sent
    };
    loop {
        let chunk = match reader.fill_buf() {
            Ok([]) => break,
            Ok(chunk) => chunk,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                emit(error.to_string().as_bytes(), false);
                break;
            }
        };
        let newline = chunk.iter().position(|&byte| byte == b'\n');
        let count = newline.unwrap_or(chunk.len());
        let keep = count.min(OUTPUT_LINE_BYTES - line.len());
        line.extend_from_slice(&chunk[..keep]);
        truncated |= keep < count;
        reader.consume(count + usize::from(newline.is_some()));
        if newline.is_some() {
            if !emit(&line, truncated) {
                return;
            }
            line.clear();
            truncated = false;
        }
    }
    if !line.is_empty() {
        emit(&line, truncated);
    }
}
