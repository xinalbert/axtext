//! AppKit menu actions are queued for the editor's event loop.

use super::GROUPS;
use crate::cmd::Cmd;
use crate::i18n::Locale;
use egui::{Event, Key, Modifiers};
use objc2::rc::Retained;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSEventModifierFlags as Flags, NSMenu, NSMenuItem, NSMenuItemValidation,
    NSPasteboard, NSPasteboardTypeString,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use std::cell::{Cell, RefCell};

struct MenuState {
    ctx: egui::Context,
    commands: Vec<Cmd>,
    pending: RefCell<Vec<usize>>,
    active: Cell<bool>,
    read_only: Cell<bool>,
    has_document: Cell<bool>,
    comparison_active: Cell<bool>,
    table_preview_active: Cell<bool>,
    can_toggle_table_preview: Cell<bool>,
    text_field_focused: Cell<bool>,
    settings_open: Cell<bool>,
    file_actions: Cell<u16>,
}

impl MenuState {
    fn allows(&self, index: usize) -> bool {
        self.commands.get(index).is_some_and(|cmd| {
            matches!(cmd, Cmd::Quit)
                || (self.active.get()
                    && match cmd {
                        Cmd::FileAction(action) => crate::ui::file_actions::FileAction::ALL
                            .iter().position(|candidate| candidate == action)
                            .is_some_and(|index| self.file_actions.get() & (1 << index) != 0),
                        _ => true,
                    }
                    && (!self.settings_open.get() || cmd.available_in_settings())
                    && (cmd != &Cmd::ToggleTablePreview || self.can_toggle_table_preview.get())
                    && ((self.text_field_focused.get()
                        && matches!(cmd, Cmd::Undo | Cmd::Redo | Cmd::Cut | Cmd::Copy | Cmd::RequestPaste | Cmd::SelectAll))
                        || if self.comparison_active.get() {
                            cmd.available_in_comparison(self.has_document.get())
                        } else if self.table_preview_active.get() {
                            cmd.available_in_table_preview()
                        } else {
                            self.has_document.get() || !cmd.requires_document()
                        })
                    && (!cmd.edits_document()
                        || self.text_field_focused.get()
                        || !self.read_only.get()))
        })
    }
}

define_class!(
    // SAFETY: NSObject supports subclassing. AppKit calls this target on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = MenuState]
    struct MenuTarget;

    unsafe impl NSObjectProtocol for MenuTarget {}

    impl MenuTarget {
        #[unsafe(method(axtextPerformMenuCommand:))]
        fn perform_command(&self, item: &NSMenuItem) {
            let state = self.ivars();
            let index = item.tag() as usize;
            if state.allows(index) {
                state.pending.borrow_mut().push(index);
                state.ctx.request_repaint();
            }
        }
    }

    unsafe impl NSMenuItemValidation for MenuTarget {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            self.ivars().allows(item.tag() as usize)
        }
    }
);

pub(crate) struct NativeMenu {
    target: Retained<MenuTarget>,
    labels: Vec<(Retained<NSMenuItem>, &'static str)>,
}

impl NativeMenu {
    pub(crate) fn install(ctx: &egui::Context, locale: Locale) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let application = NSApplication::sharedApplication(mtm);
        // winit installs the application menu before eframe creates the editor.
        let menubar = application.mainMenu()?;
        let app_menu = menubar.itemAtIndex(0)?.submenu()?;
        let application_items = app_menu.itemArray();
        let quit = application_items
            .iter()
            .find(|item| item.action() == Some(sel!(terminate:)))?;

        let commands: Vec<_> = GROUPS
            .iter()
            .flat_map(|(_, commands)| commands.iter().cloned())
            .collect();
        let quit_index = commands.iter().position(|cmd| matches!(cmd, Cmd::Quit))?;
        let about_index = commands.iter().position(|cmd| matches!(cmd, Cmd::About))?;
        let target = MenuTarget::alloc(mtm).set_ivars(MenuState {
            ctx: ctx.clone(),
            commands,
            pending: RefCell::default(),
            active: Cell::new(true),
            read_only: Cell::new(false),
            has_document: Cell::new(true),
            comparison_active: Cell::new(false),
            table_preview_active: Cell::new(false),
            can_toggle_table_preview: Cell::new(false),
            text_field_focused: Cell::new(false),
            settings_open: Cell::new(false),
            file_actions: Cell::new(0),
        });
        // SAFETY: NSObject's initializer takes no arguments.
        let target: Retained<MenuTarget> = unsafe { msg_send![super(target), init] };
        let mut labels = Vec::new();
        for item in application_items.iter() {
            let action = item.action();
            let id = if action == Some(sel!(terminate:)) {
                Cmd::Quit.describe().0
            } else if action == Some(sel!(orderFrontStandardAboutPanel:)) {
                bind(&item, &target, about_index);
                "native-about"
            } else if action == Some(sel!(hide:)) {
                "native-hide"
            } else if action == Some(sel!(hideOtherApplications:)) {
                "native-hide-others"
            } else if action == Some(sel!(unhideAllApplications:)) {
                "native-show-all"
            } else if item.submenu().is_some() {
                "native-services"
            } else {
                continue;
            };
            labels.push((item, id));
        }
        bind(&quit, &target, quit_index);

        let mut index = 0;
        for &(id, commands) in GROUPS {
            let title = NSString::from_str(&locale.text(id));
            let menu = NSMenu::initWithTitle(mtm.alloc(), &title);
            let heading = NSMenuItem::new(mtm);
            heading.setTitle(&title);
            for cmd in commands {
                if matches!(cmd, Cmd::FileAction(crate::ui::file_actions::FileAction::Open)) {
                    menu.addItem(&NSMenuItem::separatorItem(mtm));
                }
                if !matches!(cmd, Cmd::Quit) {
                    let (key, flags) = key_equivalent(cmd);
                    // SAFETY: The menu item's action takes one NSMenuItem argument.
                    let item = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            mtm.alloc(),
                            &NSString::from_str(&locale.text(cmd.describe().0)),
                            Some(sel!(axtextPerformMenuCommand:)),
                            &NSString::from_str(key),
                        )
                    };
                    item.setKeyEquivalentModifierMask(flags);
                    bind(&item, &target, index);
                    if matches!(cmd, Cmd::OpenSettings) {
                        app_menu.insertItem_atIndex(&item, 1);
                    } else {
                        menu.addItem(&item);
                    }
                    labels.push((item, cmd.describe().0));
                }
                index += 1;
            }
            heading.setSubmenu(Some(&menu));
            menubar.addItem(&heading);
            labels.push((heading, id));
        }

        let menu = Self { target, labels };
        menu.localize(locale);
        Some(menu)
    }

    pub(crate) fn localize(&self, locale: Locale) {
        for (item, id) in &self.labels {
            let title = NSString::from_str(&locale.text(id));
            item.setTitle(&title);
            if let Some(submenu) = item.submenu() {
                submenu.setTitle(&title);
            }
        }
    }

    pub(crate) fn take_commands(&self) -> Vec<Cmd> {
        let state = self.target.ivars();
        state
            .pending
            .take()
            .into_iter()
            .map(|index| state.commands[index].clone())
            .collect()
    }

    pub(crate) fn route_field_edits(&self, events: &mut Vec<Event>) {
        let state = self.target.ivars();
        let mut pending = state.pending.borrow_mut();
        let edits = pending
            .iter()
            .take_while(|&&index| route_field_edit(&state.commands[index], events))
            .count();
        pending.drain(..edits);
    }

    pub(crate) fn update(&self, active: bool, read_only: bool, has_document: bool, comparison_active: bool, table_preview: (bool, bool), text_field_focused: bool, settings_open: bool, file_actions: u16) {
        let state = self.target.ivars();
        state.active.set(active);
        state.read_only.set(read_only);
        state.has_document.set(has_document);
        state.comparison_active.set(comparison_active);
        state.table_preview_active.set(table_preview.0);
        state.can_toggle_table_preview.set(table_preview.1);
        state.text_field_focused.set(text_field_focused);
        state.settings_open.set(settings_open);
        state.file_actions.set(file_actions);
    }
}

fn bind(item: &NSMenuItem, target: &MenuTarget, index: usize) {
    item.setTag(index as isize);
    // SAFETY: NativeMenu retains the target for the app's lifetime. The selector accepts NSMenuItem.
    unsafe {
        item.setTarget(Some(target.as_ref()));
        item.setAction(Some(sel!(axtextPerformMenuCommand:)));
    }
}

fn key_equivalent(cmd: &Cmd) -> (&'static str, Flags) {
    use Cmd::*;
    let command = Flags::Command;
    let shift = command | Flags::Shift;
    let option = command | Flags::Option;
    match cmd {
        New => ("n", command),
        Open => ("o", command),
        OpenSettings => (",", command),
        Save => ("s", command),
        SaveAs => ("s", shift),
        SaveAll => ("s", option),
        Close => ("w", command),
        CloseAll => ("w", option),
        Undo => ("z", command),
        Redo => ("z", shift),
        Cut => ("x", command),
        Copy => ("c", command),
        RequestPaste => ("v", command),
        SelectAll => ("a", command),
        Find => ("f", command),
        FindInFiles => ("f", option | Flags::Shift),
        Replace => ("f", option),
        GotoLine => ("g", Flags::Control),
        ShowGit => ("g", Flags::Control | Flags::Shift),
        CommandPalette => ("p", shift),
        FontLarger => ("=", command),
        FontSmaller => ("-", command),
        FontReset => ("0", command),
        _ => ("", Flags::empty()),
    }
}

fn route_field_edit(cmd: &Cmd, events: &mut Vec<Event>) -> bool {
    let (key, shift) = match cmd {
        Cmd::Copy => {
            events.push(Event::Copy);
            return true;
        }
        Cmd::Cut => {
            events.push(Event::Cut);
            return true;
        }
        Cmd::RequestPaste => {
            // SAFETY: AppKit exports this constant as an immutable NSString.
            if let Some(text) =
                NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString })
            {
                events.push(Event::Paste(text.to_string().replace("\r\n", "\n")));
            }
            return true;
        }
        Cmd::SelectAll => (Key::A, false),
        Cmd::Undo => (Key::Z, false),
        Cmd::Redo => (Key::Z, true),
        _ => return false,
    };
    for pressed in [true, false] {
        events.push(Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers {
                command: true,
                mac_cmd: true,
                shift,
                ..Modifiers::NONE
            },
        });
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_window_disables_document_commands_but_keeps_field_edits() {
        let state = MenuState {
            ctx: egui::Context::default(),
            commands: vec![
                Cmd::New,
                Cmd::Open,
                Cmd::Save,
                Cmd::CloseAll,
                Cmd::Copy,
                Cmd::CloseWindow,
            ],
            pending: RefCell::default(),
            active: Cell::new(true),
            read_only: Cell::new(false),
            has_document: Cell::new(false),
            comparison_active: Cell::new(false),
            table_preview_active: Cell::new(false),
            can_toggle_table_preview: Cell::new(false),
            text_field_focused: Cell::new(false),
            settings_open: Cell::new(false),
            file_actions: Cell::new(0),
        };
        assert!(state.allows(0) && state.allows(1) && state.allows(5));
        assert!(!state.allows(2) && !state.allows(3) && !state.allows(4));
        state.text_field_focused.set(true);
        assert!(state.allows(4));
        assert!(!state.allows(2) && !state.allows(3));
        state.has_document.set(true);
        assert!(state.allows(2) && state.allows(3));
    }
}
