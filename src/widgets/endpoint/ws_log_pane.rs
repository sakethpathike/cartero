// Copyright 2024-2026 the Cartero authors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.
//
// SPDX-License-Identifier: GPL-3.0-or-later
use glib::Object;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::glib;
use gtk::prelude::WidgetExt;

glib::wrapper! {
    pub struct WsLogEntry(ObjectSubclass<log_entry_imp::WsLogEntry>);
}

mod log_entry_imp {
    use glib::Properties;
    use glib::prelude::*;
    use gtk::glib;
    use gtk::subclass::prelude::*;
    use std::cell::RefCell;

    #[derive(Properties, Default)]
    #[properties(wrapper_type = super::WsLogEntry)]
    pub struct WsLogEntry {
        #[property(get, set)]
        text: RefCell<String>,
        #[property(get, set)]
        sent: RefCell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for WsLogEntry {
        const NAME: &'static str = "CarteroWsLogEntry";
        type Type = super::WsLogEntry;
    }

    #[glib::derived_properties]
    impl ObjectImpl for WsLogEntry {}
}

impl WsLogEntry {
    pub fn new(text: &str, sent: bool) -> Self {
        Object::builder()
            .property("text", text)
            .property("sent", sent)
            .build()
    }
}

mod imp {
    use crate::widgets::ErrorPane;
    use glib::subclass::InitializingObject;
    use gtk::gio::{self, SimpleAction, SimpleActionGroup};
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;
    use gtk::{CompositeTemplate, ListItem};
    use std::cell::OnceCell;

    #[derive(CompositeTemplate, Default)]
    #[template(resource = "/es/danirod/Cartero/ws_log_pane.ui")]
    pub struct WsLogPane {
        #[template_child]
        pub(super) connection_status: TemplateChild<gtk::Label>,
        #[template_child]
        pub(super) connection_spinner: TemplateChild<gtk::Spinner>,
        #[template_child]
        clear_logs: TemplateChild<gtk::Button>,
        #[template_child]
        log_list: TemplateChild<gtk::ListView>,
        // we gotta initialize (set) ListStore once and append in it rather
        // than changing the state of `entries` itself
        pub(super) entries: OnceCell<gio::ListStore>,
        #[template_child]
        pub(crate) log_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub(crate) error_pane: TemplateChild<ErrorPane>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for WsLogPane {
        const NAME: &'static str = "CarteroWsLogPane";
        type Type = super::WsLogPane;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for WsLogPane {
        fn constructed(&self) {
            self.parent_constructed();

            let entries = gio::ListStore::new::<super::WsLogEntry>();

            let factory = gtk::SignalListItemFactory::new();
            factory.connect_setup(|_, obj| {
                let item = obj.downcast_ref::<ListItem>().unwrap();
                let label = gtk::Label::new(None);
                label.set_xalign(0.0);
                label.set_margin_top(6);
                label.set_margin_bottom(6);
                label.set_margin_start(12);
                label.set_margin_end(12);
                label.set_wrap(true);
                label.set_selectable(true);
                item.set_child(Some(&label));
            });
            factory.connect_bind(|_, obj| {
                let item = obj.downcast_ref::<ListItem>().unwrap();
                let entry = item.item().and_downcast::<super::WsLogEntry>().unwrap();
                let label = item.child().and_downcast::<gtk::Label>().unwrap();
                let prefix = if entry.sent() {
                    "[SENT] "
                } else {
                    "[RECEIVED] "
                };
                label.set_text(&format!("{}{}", prefix, entry.text()));
            });

            // `gio::ListStore` is a `GObject` (https://docs.gtk.org/gio/class.ListStore.html),
            // which is reference-counted under the hood (like Arc/Rc). cloning it just
            // increments the refcount rather than allocating a separate object copy, so both
            // handles point to the same object in memory, exactly what we want here.
            // ref: https://www.reddit.com/r/learnrust/comments/1bw9fzx/comment/ky630cn,
            // https://blogs.gnome.org/christopherdavis/2022/01/14/explaining-clone-macro/#:~:text=There%E2%80%99s%20something%20very%20nice%20about%20GObjects%20though%3A%20all%20GObjects%20are%20reference%2Dcounted%2E
            let model = gtk::NoSelection::new(Some(entries.clone()));
            self.log_list.set_model(Some(&model));
            self.log_list.set_factory(Some(&factory));
            self.entries.set(entries).unwrap();

            self.init_actions();
        }
    }

    impl WidgetImpl for WsLogPane {}
    impl BoxImpl for WsLogPane {}

    impl WsLogPane {
        fn init_actions(&self) {
            let action_clear = SimpleAction::new("clear", None);
            action_clear.connect_activate(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |_, _| {
                    imp.entries.get().unwrap().remove_all();
                }
            ));
            let action_group = SimpleActionGroup::new();
            action_group.add_action(&action_clear);
            self.obj().insert_action_group("wslog", Some(&action_group));
        }
    }
}

glib::wrapper! {
    pub struct WsLogPane(ObjectSubclass<imp::WsLogPane>)
        @extends gtk::Widget, gtk::Box,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for WsLogPane {
    fn default() -> Self {
        Object::builder().build()
    }
}

impl WsLogPane {
    pub fn append_entry(&self, text: &str, sent: bool) {
        let entry = WsLogEntry::new(text, sent);
        self.imp().entries.get().unwrap().append(&entry);
    }

    pub fn show_error(&self, title: &str, description: &str) {
        let imp = self.imp();
        imp.error_pane.set_title(title);
        imp.error_pane.set_subtitle(description);
        imp.log_stack.set_visible_child_name("error");
    }

    pub fn show_logs(&self) {
        self.imp().log_stack.set_visible_child_name("logs");
    }

    pub fn set_connected(&self) {
        use gettextrs::gettext;
        self.imp()
            .connection_status
            .set_label(&gettext("Connected"));
        self.imp().connection_spinner.set_spinning(false);
        self.imp().connection_spinner.set_visible(false);
    }

    pub fn set_disconnected(&self) {
        use gettextrs::gettext;
        self.imp()
            .connection_status
            .set_label(&gettext("Disconnected"));
        self.imp().connection_spinner.set_spinning(false);
        self.imp().connection_spinner.set_visible(false);
    }

    pub fn set_connecting(&self) {
        use gettextrs::gettext;
        self.imp()
            .connection_status
            .set_label(&gettext("Connecting\u{2026}"));
        self.imp().connection_spinner.set_spinning(true);
        self.imp().connection_spinner.set_visible(true);
    }
}
