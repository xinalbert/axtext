//! AppKit menu actions are queued for the editor's event loop.

use super::{check_label, commands, is_checked, label, plugin_label, Entry, GROUPS};
use crate::cmd::Cmd;
use crate::i18n::Locale;
use crate::ui::{App, Tab};
use egui::{Event, Key, Modifiers};
use objc2::rc::Retained;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags as Flags,
    NSMenu, NSMenuItem, NSMenuItemValidation, NSPasteboard, NSPasteboardTypeString,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use std::cell::{Cell, RefCell};

struct MenuState {
    ctx: egui::Context,
    commands: Vec<Cmd>,
    checked: RefCell<Vec<Option<bool>>>,
    pending: RefCell<Vec<Cmd>>,
    plugins: RefCell<Vec<(String, bool)>>,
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
        if let Some(index) = index.checked_sub(self.commands.len()) {
            return self.active.get() && self.plugins.borrow().get(index).is_some_and(|entry| entry.1);
        }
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

    fn enqueue(&self, index: usize) {
        if !self.allows(index) {
            return;
        }
        // The focused window or plugin list can change before the event loop drains the queue.
        let cmd = if let Some(cmd) = self.commands.get(index) {
            cmd.clone()
        } else {
            Cmd::RunPlugin(self.plugins.borrow()[index - self.commands.len()].0.clone())
        };
        self.pending.borrow_mut().push(cmd);
        self.ctx.request_repaint();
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
            self.ivars().enqueue(item.tag() as usize);
        }
    }

    unsafe impl NSMenuItemValidation for MenuTarget {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            let state = self.ivars();
            let index = item.tag() as usize;
            if let Some(Some(checked)) = state.checked.borrow().get(index).copied() {
                item.setState(if checked { NSControlStateValueOn } else { NSControlStateValueOff });
            }
            state.allows(index)
        }
    }
);

pub(crate) struct NativeMenu {
    target: Retained<MenuTarget>,
    labels: Vec<(Retained<NSMenuItem>, &'static str)>,
    plugins_menu: Retained<NSMenu>,
    plugin_item_start: isize,
    plugin_locale: Cell<Locale>,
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
            .flat_map(|(_, entries)| commands(entries).cloned())
            .collect();
        let quit_index = commands.iter().position(|cmd| matches!(cmd, Cmd::Quit))?;
        let about_index = commands.iter().position(|cmd| matches!(cmd, Cmd::About))?;
        let target = MenuTarget::alloc(mtm).set_ivars(MenuState {
            ctx: ctx.clone(),
            commands,
            checked: RefCell::default(),
            pending: RefCell::default(),
            plugins: RefCell::default(),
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

        let make_command = |cmd: &Cmd| {
            let index = target.ivars().commands.iter().position(|entry| entry == cmd).unwrap();
            let (key, flags) = key_equivalent(cmd);
            // SAFETY: The menu item's action takes one NSMenuItem argument.
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc(),
                    &NSString::from_str(&locale.text(label(cmd))),
                    Some(sel!(axtextPerformMenuCommand:)),
                    &NSString::from_str(key),
                )
            };
            item.setKeyEquivalentModifierMask(flags);
            bind(&item, &target, index);
            item
        };
        let mut plugin_items = None;
        for &(id, entries) in GROUPS {
            let (heading, menu) = submenu(mtm, locale, id);
            for entry in entries {
                match entry {
                    Entry::Command(Cmd::Quit) => {}
                    Entry::Command(cmd) => {
                        let item = make_command(cmd);
                        if matches!(cmd, Cmd::OpenSettings) {
                            app_menu.insertItem_atIndex(&item, 1);
                        } else {
                            menu.addItem(&item);
                        }
                        labels.push((item, label(cmd)));
                    }
                    Entry::Separator => menu.addItem(&NSMenuItem::separatorItem(mtm)),
                    Entry::Submenu(id, commands) => {
                        let (item, children) = submenu(mtm, locale, id);
                        for cmd in *commands {
                            let child = make_command(cmd);
                            children.addItem(&child);
                            labels.push((child, label(cmd)));
                        }
                        menu.addItem(&item);
                        labels.push((item, *id));
                    }
                    Entry::PluginCommands => {
                        plugin_items = Some((menu.clone(), menu.numberOfItems()));
                    }
                }
            }
            menubar.addItem(&heading);
            labels.push((heading, id));
        }

        let (plugins_menu, plugin_item_start) = plugin_items?;
        let menu = Self {
            target,
            labels,
            plugins_menu,
            plugin_item_start,
            plugin_locale: Cell::new(locale),
        };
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
        self.target.ivars().pending.take()
    }

    pub(crate) fn route_field_edits(&self, events: &mut Vec<Event>) {
        let state = self.target.ivars();
        let mut pending = state.pending.borrow_mut();
        let edits = pending
            .iter()
            .take_while(|cmd| route_field_edit(cmd, events))
            .count();
        pending.drain(..edits);
    }

    pub(crate) fn update(&self, editor: &App) {
        let state = self.target.ivars();
        state.active.set(editor.menu_commands_active());
        state.read_only.set(editor.tabs.get(editor.cur).is_some_and(Tab::is_read_only));
        state.has_document.set(!editor.tabs.is_empty());
        state.comparison_active.set(editor.comparison_active());
        state.table_preview_active.set(editor.table_preview_active());
        state.can_toggle_table_preview.set(editor.can_toggle_table_preview());
        state.text_field_focused.set(editor.native_field_focused);
        state.settings_open.set(editor.settings_active());
        state.file_actions.set(editor.file_action_mask());

        {
            let mut checked = state.checked.borrow_mut();
            checked.clear();
            checked.extend(state.commands.iter().map(|cmd| {
                check_label(cmd).map(|_| is_checked(editor, cmd))
            }));
        }
        self.update_plugins(editor);
    }

    fn update_plugins(&self, editor: &App) {
        let state = self.target.ivars();
        let mut plugins = state.plugins.borrow_mut();
        if self.plugin_locale.get() == editor.locale
            && plugins.iter().map(|(name, _)| name.as_str()).eq(editor.console.plugins.ids())
        {
            for (name, enabled) in plugins.iter_mut() {
                *enabled = editor.available_plugin(name);
            }
            return;
        }
        let entries: Vec<_> = editor.console.plugins.ids()
            .map(|name| (name.to_owned(), editor.available_plugin(name)))
            .collect();
        plugins.clone_from(&entries);
        drop(plugins);
        self.plugin_locale.set(editor.locale);

        let menu = &self.plugins_menu;
        while menu.numberOfItems() > self.plugin_item_start {
            menu.removeItemAtIndex(menu.numberOfItems() - 1);
        }
        for (index, (name, _)) in entries.iter().enumerate() {
            let item = NSMenuItem::new(self.target.mtm());
            item.setTitle(&NSString::from_str(&plugin_label(editor, name)));
            bind(&item, &self.target, state.commands.len() + index);
            menu.addItem(&item);
        }
    }
}

fn submenu(mtm: MainThreadMarker, locale: Locale, id: &'static str) -> (Retained<NSMenuItem>, Retained<NSMenu>) {
    let title = NSString::from_str(&locale.text(id));
    let menu = NSMenu::initWithTitle(mtm.alloc(), &title);
    let heading = NSMenuItem::new(mtm);
    heading.setTitle(&title);
    heading.setSubmenu(Some(&menu));
    (heading, menu)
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
            checked: RefCell::default(),
            plugins: RefCell::default(),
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

        let index = state.commands.len();
        state.plugins.replace(vec![("plugin.tools.tidy".to_owned(), true)]);
        state.enqueue(index);
        state.plugins.replace(vec![("plugin.other.tidy".to_owned(), false)]);
        state.enqueue(index);
        assert_eq!(state.pending.take(), [Cmd::RunPlugin("plugin.tools.tidy".to_owned())]);
    }
}
