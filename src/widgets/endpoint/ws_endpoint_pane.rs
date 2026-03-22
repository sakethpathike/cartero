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
use crate::widgets::shell::BasePane;
use glib::Object;
use gtk::gio;
use gtk::glib;

mod imp {
    use crate::interop::{InnerError, LoadResult, SaveResult};
    use crate::settings::Settings;
    use crate::widgets::endpoint::shared;
    use crate::widgets::endpoint::ws_log_pane::WsLogPane;
    use crate::widgets::field::{CollapsedFieldTable, FieldTableListView};
    use crate::widgets::shell::BasePaneImpl;
    use adw::subclass::breakpoint_bin::BreakpointBinImpl;
    use cartero_http::RequestError;
    use cartero_objects::{EnvFile, Field, Request};
    use cartero_tungstenite_client::{WsCommand, WsEvent, start_ws_streaming};
    use formatx::formatx;
    use gettextrs::ngettext;
    use glib::Properties;
    use glib::subclass::InitializingObject;
    use gtk::gio::{self, Cancellable, FileCreateFlags, SimpleAction, SimpleActionGroup};
    use gtk::subclass::prelude::*;
    use gtk::{ClosureExpression, CompositeTemplate, prelude::*};
    use std::cell::{OnceCell, RefCell};
    use std::sync::{Arc, Mutex};
    use tokio::sync::broadcast::{Sender, channel};

    #[derive(CompositeTemplate, Properties, Default)]
    #[template(resource = "/es/danirod/Cartero/ws_endpoint_pane.ui")]
    #[properties(wrapper_type = super::WsEndpointPane)]
    pub struct WsEndpointPane {
        settings: Settings,

        #[template_child]
        shortcuts: TemplateChild<gtk::ShortcutController>,
        #[template_child(id = "cancel")]
        cancel_button: TemplateChild<gtk::Button>,
        #[template_child]
        parameter_pane: TemplateChild<FieldTableListView>,
        #[template_child]
        header_pane: TemplateChild<FieldTableListView>,
        #[template_child]
        variable_pane: TemplateChild<FieldTableListView>,
        #[template_child]
        request_url: TemplateChild<gtk::Entry>,
        #[template_child]
        paned: TemplateChild<gtk::Paned>,
        #[template_child]
        env_variables: TemplateChild<CollapsedFieldTable>,
        #[template_child]
        env_file_status: TemplateChild<gtk::Stack>,
        #[template_child]
        response_pane: TemplateChild<WsLogPane>,
        #[template_child]
        payload_input: TemplateChild<gtk::TextView>,

        #[property(get, set, name = "read-only")]
        read_only: RefCell<bool>,

        #[property(get, set)]
        request: RefCell<Request>,
        request_signal_group: OnceCell<glib::SignalGroup>,

        #[property(get, set)]
        show_env_variables: RefCell<bool>,
        #[property(get, set)]
        env_file: RefCell<EnvFile>,

        #[property(get)]
        request_binding_group: RefCell<glib::BindingGroup>,

        #[property(get, set, nullable)]
        file: RefCell<Option<gio::File>>,

        #[property(get, set)]
        dirty: RefCell<bool>,

        #[property(get, set)]
        busy: RefCell<bool>,

        #[property(get, set)]
        connected: RefCell<bool>,

        action_group: OnceCell<SimpleActionGroup>,
        variable_changing: Arc<Mutex<bool>>,
        command_sender: RefCell<Option<Sender<WsCommand>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for WsEndpointPane {
        const NAME: &'static str = "CarteroWsEndpointPane";
        type Type = super::WsEndpointPane;
        type ParentType = crate::widgets::shell::BasePane;

        fn class_init(klass: &mut Self::Class) {
            WsLogPane::ensure_type();
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(obj: &InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for WsEndpointPane {
        fn constructed(&self) {
            self.parent_constructed();
            self.init_shortcuts();
            self.init_request_binding_group();
            self.init_request_signal_group();
            self.init_env_file();
            self.init_settings();
            self.init_actions();

            let obj = self.obj();
            obj.property_expression("busy")
                .chain_closure::<gtk::gdk::Cursor>(glib::closure!(
                    |_: &super::WsEndpointPane, busy: bool| {
                        if busy {
                            gtk::gdk::Cursor::from_name("wait", None)
                        } else {
                            None
                        }
                    }
                ))
                .bind(&*obj, "cursor", Some(&*obj));
        }
    }

    impl WidgetImpl for WsEndpointPane {}
    impl BreakpointBinImpl for WsEndpointPane {}

    impl BasePaneImpl for WsEndpointPane {
        fn lookup_action(&self, name: &str) -> Option<gio::Action> {
            self.action_group
                .get()
                .expect("No action_group is prepared")
                .lookup_action(name)
        }

        fn load(&self) -> LoadResult {
            let Some(file) = self.obj().file() else {
                return LoadResult::Anonymous;
            };

            let contents = file.load_contents(gio::Cancellable::NONE);
            match contents {
                Ok((contents, _)) => {
                    let input = String::from_utf8_lossy(&contents).to_string();
                    match cartero_file_format::deserialize_request(&input) {
                        Ok(result) => {
                            let request = result.object();
                            self.obj().set_request(request);
                            let warnings = result.warnings();
                            if warnings.is_empty() {
                                LoadResult::Successful
                            } else {
                                LoadResult::Warning(warnings)
                            }
                        }
                        Err(e) => LoadResult::Error(InnerError::InteropError(e)),
                    }
                }
                Err(e) => LoadResult::Error(InnerError::GlibError(e)),
            }
        }

        fn save(&self) -> SaveResult {
            let Some(file) = self.obj().file() else {
                return SaveResult::Anonymous;
            };

            let create_file_backup = self.settings.get::<bool>("create-backup-files");
            let request = self.obj().request();
            match cartero_file_format::serialize_request(&request) {
                Ok(contents) => {
                    let saved = file.replace_contents(
                        contents.as_bytes(),
                        None,
                        create_file_backup,
                        FileCreateFlags::NONE,
                        Cancellable::NONE,
                    );
                    match saved {
                        Ok(_) => {
                            self.obj().set_dirty(false);
                            SaveResult::Successful
                        }
                        Err(e) => SaveResult::Error(InnerError::GlibError(e)),
                    }
                }
                Err(e) => SaveResult::Error(InnerError::InteropError(e)),
            }
        }

        fn duplicate(&self) -> crate::widgets::shell::BasePane {
            let new_request = self.obj().request().dup();
            let pane = glib::Object::builder::<super::WsEndpointPane>()
                .property("request", new_request)
                .build();
            pane.set_dirty(true);
            pane.upcast()
        }
    }

    #[gtk::template_callbacks]
    impl WsEndpointPane {
        fn init_env_file(&self) {
            self.update_env_file();
            self.obj().connect_file_notify(|pane| {
                pane.imp().update_env_file();
            });

            self.update_env_data();
            self.obj().env_file().connect_items_changed(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |_, _, _, _| {
                    imp.update_env_data();
                }
            ));

            self.settings.connect_changed(
                Some("read-env-files"),
                glib::clone!(
                    #[weak(rename_to = imp)]
                    self,
                    move |_, _| {
                        imp.update_env_file();
                    }
                ),
            );
        }

        fn update_env_data(&self) {
            let entries = self
                .obj()
                .env_file()
                .iter::<Field>()
                .filter_map(|item| item.ok().map(|field| (field.key(), field.value())))
                .collect::<Vec<(String, String)>>();
            let toggle_prompt = formatx!(
                ngettext(
                    "Show {} variable from .env",
                    "Show {} variables from .env",
                    entries.len() as u32
                ),
                entries.len()
            )
            .unwrap();
            let pregenerated = self.env_variables.field_table();
            pregenerated.reconcile(&entries);
            pregenerated.iter::<Field>().for_each(|item| {
                if let Ok(field) = item {
                    field.set_masked(true);
                }
            });
            self.env_variables.set_title(toggle_prompt.as_str());
            self.env_variables.set_subtitle(
                self.obj()
                    .env_file()
                    .file()
                    .map(|p| p.path().expect("No path for file?").display().to_string())
                    .unwrap_or_default()
                    .as_str(),
            );
        }

        fn update_env_file(&self) {
            let allow_env = self.settings.boolean("read-env-files");

            let env_file = if allow_env {
                self.obj()
                    .file()
                    .and_then(|file| EnvFile::locate_for_path(&file))
            } else {
                None
            };
            self.obj().env_file().set_file(env_file.as_ref());

            if allow_env {
                if self.obj().file().is_none() {
                    self.env_file_status.set_visible_child_name("unsaved-file");
                } else if env_file.is_none() {
                    self.env_file_status.set_visible_child_name("not-found");
                } else {
                    self.env_file_status.set_visible_child_name("toggle");
                }
            } else {
                self.env_file_status.set_visible_child_name("env-disabled");
            }
        }

        fn init_shortcuts(&self) {
            let focus_url_trigger = if cfg!(target_os = "macos") {
                "<Meta>l"
            } else {
                "<Primary>l"
            };
            let focus_url = gtk::Shortcut::builder()
                .trigger(&gtk::ShortcutTrigger::parse_string(focus_url_trigger).unwrap())
                .action(&gtk::ShortcutAction::parse_string("action(endpoint.focus-url)").unwrap())
                .build();
            self.shortcuts.add_shortcut(focus_url);
        }

        fn init_request_binding_group(&self) {
            let binding_group = self.request_binding_group.borrow();

            binding_group
                .bind("url", &*self.request_url, "text")
                .bidirectional()
                .sync_create()
                .build();
            binding_group
                .bind("params", &*self.parameter_pane, "table")
                .sync_create()
                .build();
            binding_group
                .bind("headers", &*self.header_pane, "table")
                .sync_create()
                .build();
            binding_group
                .bind("variables", &*self.variable_pane, "table")
                .sync_create()
                .build();

            binding_group.set_source(Some(&self.obj().request()));

            let binding_group_2 = binding_group.clone();
            self.obj().connect_request_notify(glib::clone!(
                #[weak]
                binding_group_2,
                move |ep: &super::WsEndpointPane| {
                    binding_group_2.set_source(Some(&ep.request()));
                }
            ));
        }

        fn init_request_signal_group(&self) {
            let obj = self.obj();

            let request_signal_group = glib::SignalGroup::new::<Request>();
            request_signal_group.connect_closure(
                "changed",
                false,
                glib::closure_local!(
                    #[weak]
                    obj,
                    move |_: &Request, _: &str| {
                        obj.set_dirty(true);
                    }
                ),
            );

            request_signal_group.set_target(Some(&obj.request()));
            obj.connect_request_notify(glib::clone!(
                #[weak]
                request_signal_group,
                move |pane| {
                    request_signal_group.set_target(Some(&pane.request()));
                }
            ));
            self.request_signal_group.set(request_signal_group).unwrap();
        }

        fn init_settings(&self) {
            let initial_position = self.settings.get("paned-position");
            self.paned.set_position(initial_position);

            self.paned.connect_position_notify(move |paned| {
                let settings = crate::settings::Settings::default();
                let _ = settings.set("paned-position", paned.position());
            });
        }

        fn init_actions(&self) {
            let obj = self.obj();

            let action_focus_url = SimpleAction::new("focus-url", None);
            action_focus_url.connect_activate(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |_, _| {
                    imp.request_url.grab_focus();
                }
            ));

            let action_connect = SimpleAction::new("connect", None);
            action_connect.connect_activate(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |_, _| {
                    imp.action_connect();
                }
            ));

            let action_disconnect = SimpleAction::new("disconnect", None);
            action_disconnect.connect_activate(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |_, _| {
                    imp.action_disconnect();
                }
            ));

            let action_send_message = SimpleAction::new("send_message", None);
            action_send_message.connect_activate(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |_, _| {
                    imp.action_send_message();
                }
            ));

            let action_reload_env = SimpleAction::new("reload-env", None);
            action_reload_env.connect_activate(glib::clone!(
                #[weak(rename_to = imp)]
                self,
                move |_, _| {
                    imp.update_env_file();
                }
            ));

            let text = self.request_url.property_expression("text");
            let connected = obj.property_expression("connected");

            ClosureExpression::new::<bool>(
                &[&text, &connected],
                glib::closure!(|_: &super::WsEndpointPane, text: &str, connected: bool| {
                    !(connected || text.is_empty())
                }),
            )
            .bind(&action_connect, "enabled", Some(&*obj));

            connected.bind(&action_disconnect, "enabled", gtk::Widget::NONE);
            connected.bind(&action_send_message, "enabled", gtk::Widget::NONE);

            action_disconnect
                .bind_property("enabled", &*self.cancel_button, "visible")
                .sync_create()
                .build();

            let action_group = SimpleActionGroup::new();
            action_group.add_action(&action_focus_url);
            action_group.add_action(&action_connect);
            action_group.add_action(&action_disconnect);
            action_group.add_action(&action_send_message);
            action_group.add_action(&action_reload_env);
            obj.insert_action_group("endpoint", Some(&action_group));
            self.action_group.set(action_group).unwrap();
        }

        fn action_connect(&self) {
            self.response_pane.show_logs();
            let obj = self.obj();
            obj.set_busy(true);
            self.response_pane.set_connecting();

            let (event_sender, mut event_receiver) = channel(10);
            let (command_sender, command_receiver) = channel(10);
            self.command_sender.replace(Some(command_sender));

            let (gtk_sender, gtk_receiver) = async_channel::bounded::<WsEvent>(10);
            let gtk_sender_err = gtk_sender.clone();
            let request_url = self.request_url.text().to_string();

            let headers = self
                .obj()
                .request()
                .headers()
                .iter::<Field>()
                .filter_map(|field| field.ok())
                .filter(|field| field.active())
                .map(|field| (field.key(), field.value()))
                .collect::<Vec<(String, String)>>();

            std::thread::spawn(move || {
                tokio::runtime::Runtime::new()
                    .unwrap()
                    .block_on(async move {
                        tokio::spawn(async move {
                            while let Ok(event) = event_receiver.recv().await {
                                if gtk_sender.send(event).await.is_err() {
                                    break;
                                }
                            }
                        });

                        start_ws_streaming(
                            &request_url,
                            headers,
                            None,
                            event_sender,
                            command_receiver,
                        )
                        .await
                            .unwrap_or_else(|request_error| {
                                let (title, desc) = match request_error {
                                    RequestError::EmptyUrl => (
                                        "Empty URL",
                                        "No WebSocket URL was provided.".to_string(),
                                    ),
                                    RequestError::UrlBadParse => (
                                        "Invalid URL",
                                        "The URL could not be parsed. Make sure it is a valid ws:// or wss:// address.".to_string(),
                                    ),
                                    RequestError::MissingProtocol => (
                                        "Missing Protocol",
                                        "The URL must start with ws:// or wss://.".to_string(),
                                    ),
                                    RequestError::UnsupportedProtocol(p) => (
                                        "Unsupported Protocol",
                                        format!("The protocol '{}' is not supported. Use ws:// or wss://.", p),
                                    ),
                                    RequestError::VariableNotFound(v) => (
                                        "Variable Not Found",
                                        format!("The variable '{}' is referenced in the URL but was not defined.", v),
                                    ),
                                    RequestError::BadInterpolation => (
                                        "Bad Interpolation",
                                        "A variable placeholder in the URL is malformed.".to_string(),
                                    ),
                                    RequestError::InvalidHeaderName(h) => (
                                        "Invalid Header Name",
                                        format!("'{}' is not a valid header name.", h),
                                    ),
                                    RequestError::InvalidHeaderValue(v) => (
                                        "Invalid Header Value",
                                        format!("'{}' is not a valid header value.", v),
                                    ),
                                    RequestError::ProxyConfigError(e) => (
                                        "Proxy Configuration Error",
                                        e.to_string(),
                                    ),
                                    RequestError::NetworkError(e) => (
                                        "Network Error",
                                        e.to_string(),
                                    ),
                                    RequestError::IOError(e) => (
                                        "IO Error",
                                        e.to_string(),
                                    ),
                                    _ => (
                                        "Unexpected Error",
                                        "An error occurred that should not happen in a WebSocket connection.".to_string(),
                                    ),
                                };
                                gtk_sender_err
                                    .send_blocking(WsEvent::Error(format!("{}\n{}", title, desc)))
                                    .ok();
                            });
                    });
            });

            let response_pane = self.response_pane.downgrade();
            let obj_weak = obj.downgrade();
            glib::MainContext::default().spawn_local(async move {
                while let Ok(event) = gtk_receiver.recv().await {
                    let Some(pane) = response_pane.upgrade() else {
                        break;
                    };
                    let Some(obj) = obj_weak.upgrade() else { break };
                    match event {
                        WsEvent::Connected => {
                            pane.set_connected();
                            obj.set_busy(false);
                            obj.set_connected(true);
                        }
                        WsEvent::MessageReceived(msg) => pane.append_entry(&msg, false),
                        WsEvent::Info(msg) => pane.append_entry(&msg, false),
                        WsEvent::Error(msg) => {
                            pane.show_error("Connection Error", &msg);
                            obj.set_busy(false);
                            obj.set_connected(false);
                            pane.append_entry(&msg, false);
                            pane.set_disconnected();
                        }
                        WsEvent::Disconnected => {
                            pane.set_disconnected();
                            obj.set_busy(false);
                            obj.set_connected(false);
                            obj.set_read_only(false);
                            obj.set_connected(false);
                            break;
                        }
                    }
                }
            });
        }

        fn action_disconnect(&self) {
            let obj = self.obj();
            if let Some(sender) = self.command_sender.borrow().as_ref() {
                let _ = sender.send(WsCommand::CloseConnection);
            }
            self.command_sender.replace(None);
            self.obj().set_connected(false);
            obj.set_busy(false);
            self.response_pane.set_disconnected();
        }

        fn action_send_message(&self) {
            let buf = self.payload_input.buffer();
            let text = buf.text(&buf.start_iter(), &buf.end_iter(), false);
            if text.is_empty() {
                return;
            }

            if let Some(sender) = self.command_sender.borrow().as_ref() {
                let _ = sender.send(WsCommand::SendMessage(text.to_string()));
            }

            self.response_pane.append_entry(&text, true);
        }

        fn update_url_from_query_params(&self) {
            let params_table = self.obj().request().params();
            let params = params_table
                .iter::<Field>()
                .filter_map(|p| p.ok())
                .filter(|field| field.active())
                .map(|field| (field.key(), field.value()))
                .collect::<Vec<(String, String)>>();
            let current_url = self.request_url.text().to_string();
            let next_url = shared::update_queryparams(&current_url, &params);
            self.request_url.set_text(&next_url);
        }

        fn update_query_params(&self) {
            let url = self.request_url.text().to_string();
            let params = shared::extract_queryparams(&url);
            self.obj().request().params().reconcile(&params);
        }

        #[template_callback]
        fn on_url_changed(&self) {
            #[allow(clippy::redundant_pattern_matching)]
            if let Ok(_) = self.variable_changing.try_lock() {
                self.update_query_params();
            }
        }

        #[template_callback]
        fn on_url_activated(&self) {
            let _ = self.obj().activate_action("endpoint.connect", None);
        }

        #[template_callback]
        fn on_parameters_change(&self) {
            #[allow(clippy::redundant_pattern_matching)]
            if let Ok(_) = self.variable_changing.try_lock() {
                self.update_url_from_query_params();
            }
        }
    }
}

glib::wrapper! {
    pub struct WsEndpointPane(ObjectSubclass<imp::WsEndpointPane>)
        @extends gtk::Widget, adw::BreakpointBin, BasePane,
        @implements gtk::Accessible, gio::ActionMap, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for WsEndpointPane {
    fn default() -> Self {
        Object::builder().build()
    }
}
