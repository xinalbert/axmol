//! OS menu installation and event routing for the root desktop window.

use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    task::{Context, Poll, Wake, Waker},
};

use muda::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
#[cfg(target_os = "windows")]
use raw_window_handle::HasWindowHandle as _;
use rfd::{AsyncFileDialog, FileHandle};
#[cfg(target_os = "macos")]
use winit::raw_window_handle::HasWindowHandle as _;

use crate::{
    AxmolApp, SidebarPanel,
    appearance::Appearance,
    command::{Color, Command, Selection},
    edit_menu::{EDIT_GROUPS, EditAction},
    mouse_mode::MouseMode,
    scalar_color::ScalarField,
    scene::{ProjectionMode, Representation},
    sequence_panel::SequenceCommand,
};

#[derive(Clone, Copy)]
enum Action {
    ExportImage,
    Command(Command<'static>),
    Representation(Representation),
    File(FileAction),
    Panel(SidebarPanel),
    Edit(EditAction),
    Fit,
    ToggleObjects,
    ToggleAppearance,
    ToggleSequence,
    #[cfg(target_os = "windows")]
    Quit,
}

#[derive(Clone, Copy)]
enum FileAction {
    Open,
    OpenGromacs,
    OpenTopology,
    Append,
    Attach,
    SaveSession,
    SaveLinkedSession,
    SavePng,
}

enum FileSelection {
    Open(FileHandle),
    Append(Vec<FileHandle>),
    Topology {
        gromacs: bool,
        topology: FileHandle,
        coordinates: FileHandle,
    },
    Attach(FileHandle),
    SaveSession {
        path: FileHandle,
        linked: bool,
    },
    SavePng(FileHandle),
}

type FileDialogFuture = Pin<Box<dyn Future<Output = Option<FileSelection>>>>;

struct DialogWake(egui::Context);

impl Wake for DialogWake {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint();
    }
}

pub(crate) struct NativeMenu {
    menu: Menu,
    events: Receiver<MenuEvent>,
    file_dialog: Option<FileDialogFuture>,
    actions: HashMap<MenuId, Action>,
    edit_items: Vec<(MenuItem, EditAction)>,
    projections: Vec<(CheckMenuItem, ProjectionMode)>,
    mouse_modes: Vec<(CheckMenuItem, MouseMode)>,
    representations: Vec<(CheckMenuItem, Representation)>,
    linked_session: MenuItem,
    appearance_window: CheckMenuItem,
    sequence_panel: CheckMenuItem,
}

impl NativeMenu {
    pub(crate) fn install(cc: &eframe::CreationContext<'_>) -> Result<Self, String> {
        let file = Submenu::new("&File", true);
        let edit = Submenu::new("&Edit", true);
        let selection = Submenu::new("Selection", true);
        let view = Submenu::new("&View", true);
        let representation = Submenu::new("&Representation", true);
        let measure = Submenu::new("&Measurements", true);
        let color = Submenu::new("Color by", true);
        let projection = Submenu::new("Projection", true);
        let menu = Menu::new();

        #[cfg(target_os = "macos")]
        {
            let application = Submenu::with_items(
                "AXMol",
                true,
                &[
                    &PredefinedMenuItem::hide(None),
                    &PredefinedMenuItem::hide_others(None),
                    &PredefinedMenuItem::show_all(None),
                    &PredefinedMenuItem::separator(),
                    &PredefinedMenuItem::quit(Some("Quit AXMol")),
                ],
            )
            .map_err(|error| error.to_string())?;
            menu.append(&application)
                .map_err(|error| error.to_string())?;
        }

        menu.append_items(&[&file, &edit, &view, &representation, &measure])
            .map_err(|error| error.to_string())?;
        let (send, events) = mpsc::channel();
        let mut native = Self {
            menu,
            events,
            file_dialog: None,
            actions: HashMap::new(),
            edit_items: Vec::new(),
            projections: Vec::new(),
            mouse_modes: Vec::new(),
            representations: Vec::new(),
            linked_session: MenuItem::new("Save Linked Session…", false, None),
            appearance_window: CheckMenuItem::new("Appearance", true, false, None),
            sequence_panel: CheckMenuItem::new("Sequence", true, true, None),
        };
        native
            .populate_file(&file)
            .and_then(|()| native.populate_edit(&edit))
            .map_err(|error| error.to_string())?;
        native
            .populate_display(&view, &selection, &representation, &projection, &color)
            .map_err(|error| error.to_string())?;
        native
            .add_items(
                &selection,
                &[
                    (
                        "Select All Atoms",
                        Action::Command(Command::Select(Selection::Expression("all"))),
                    ),
                    (
                        "Clear Selection",
                        Action::Command(Command::Select(Selection::Clear)),
                    ),
                    (
                        "Invert Selection",
                        Action::Command(Command::Select(Selection::Invert)),
                    ),
                ],
            )
            .and_then(|()| {
                native.add_items(
                    &measure,
                    &[(
                        "Show Measurements Panel",
                        Action::Panel(SidebarPanel::Measurements),
                    )],
                )
            })
            .map_err(|error| error.to_string())?;
        #[cfg(target_os = "macos")]
        native.menu.init_for_nsapp();
        #[cfg(target_os = "windows")]
        install_menu(&native.menu, cc)?;

        let ctx = cc.egui_ctx.clone();
        // Queue before waking eframe. The OS callback never mutates the application.
        MenuEvent::set_event_handler(Some(move |event| {
            if send.send(event).is_ok() {
                ctx.request_repaint();
            }
        }));
        Ok(native)
    }

    fn populate_edit(&mut self, menu: &Submenu) -> muda::Result<()> {
        for (index, group) in EDIT_GROUPS.into_iter().enumerate() {
            if index > 0 {
                menu.append(&PredefinedMenuItem::separator())?;
            }
            for &(label, action) in group {
                let item = MenuItem::new(label, true, action.accelerator());
                menu.append(&item)?;
                self.actions.insert(item.id().clone(), Action::Edit(action));
                self.edit_items.push((item, action));
            }
        }
        Ok(())
    }

    fn populate_file(&mut self, file: &Submenu) -> muda::Result<()> {
        self.add_items(
            file,
            &[
                ("&Open…", Action::File(FileAction::Open)),
                ("Open GROMACS…", Action::File(FileAction::OpenGromacs)),
                (
                    "Open AMBER / CHARMM…",
                    Action::File(FileAction::OpenTopology),
                ),
                ("&Add…", Action::File(FileAction::Append)),
                ("Attach Trajectory…", Action::File(FileAction::Attach)),
            ],
        )?;
        file.append(&PredefinedMenuItem::separator())?;
        self.add_items(
            file,
            &[("Save Session…", Action::File(FileAction::SaveSession))],
        )?;
        file.append(&self.linked_session)?;
        self.actions.insert(
            self.linked_session.id().clone(),
            Action::File(FileAction::SaveLinkedSession),
        );
        self.add_items(
            file,
            &[
                ("Save Viewport PNG…", Action::File(FileAction::SavePng)),
                ("Export Image…", Action::ExportImage),
            ],
        )?;
        file.append(&PredefinedMenuItem::separator())?;
        self.add_items(
            file,
            &[
                ("Load Demo", Action::Command(Command::demo())),
                ("Show Import Panel", Action::Panel(SidebarPanel::Load)),
            ],
        )?;
        let reset = Submenu::new("Reinitialize", true);
        for (scope, name) in axmol_app::commands::ResetScope::ALL {
            let mut label = name.to_owned();
            label[..1].make_ascii_uppercase();
            if scope == axmol_app::commands::ResetScope::Everything {
                label.push('…');
            }
            self.add_items(
                &reset,
                &[(&label, Action::Command(Command::Reinitialize(scope, None)))],
            )?;
        }
        file.append(&reset)?;
        #[cfg(target_os = "windows")]
        {
            file.append(&PredefinedMenuItem::separator())?;
            self.add_items(file, &[("E&xit", Action::Quit)])?;
        }
        Ok(())
    }

    fn populate_display(
        &mut self,
        view: &Submenu,
        selection: &Submenu,
        representation: &Submenu,
        projection: &Submenu,
        color: &Submenu,
    ) -> muda::Result<()> {
        for (label, mode) in [
            ("Perspective", ProjectionMode::Perspective),
            ("Orthographic", ProjectionMode::Orthographic),
        ] {
            let item = CheckMenuItem::new(label, true, false, None);
            projection.append(&item)?;
            self.actions.insert(
                item.id().clone(),
                Action::Command(Command::Projection(mode)),
            );
            self.projections.push((item, mode));
        }
        view.append(projection)?;
        let mouse = Submenu::new("Mouse Mode", true);
        for mode in MouseMode::ALL {
            let item = CheckMenuItem::new(mode.label(), true, mode == MouseMode::default(), None);
            mouse.append(&item)?;
            self.actions.insert(
                item.id().clone(),
                Action::Command(Command::Mouse(Some(mode))),
            );
            self.mouse_modes.push((item, mode));
        }
        view.append(&mouse)?;
        view.append(selection)?;
        self.add_items(
            view,
            &[
                ("Fit Scene", Action::Fit),
                ("Toggle Objects Panel", Action::ToggleObjects),
                ("Show Scene Panel", Action::Panel(SidebarPanel::Scene)),
            ],
        )?;
        view.append(&self.appearance_window)?;
        self.actions.insert(
            self.appearance_window.id().clone(),
            Action::ToggleAppearance,
        );
        view.append(&self.sequence_panel)?;
        self.actions
            .insert(self.sequence_panel.id().clone(), Action::ToggleSequence);

        for (label, kind) in [
            ("Sticks", Representation::Sticks),
            ("Spheres", Representation::Spheres),
            ("Lines", Representation::Lines),
            ("Cartoon", Representation::Cartoon),
            ("Ribbon", Representation::Ribbon),
            ("Surface", Representation::Surface),
            ("Putty", Representation::Putty),
            ("Water Dots", Representation::WaterDots),
        ] {
            let item = CheckMenuItem::new(label, true, false, None);
            representation.append(&item)?;
            self.actions
                .insert(item.id().clone(), Action::Representation(kind));
            self.representations.push((item, kind));
        }
        self.add_items(
            color,
            &[
                ("Chain", Action::Command(Command::Color(Color::Chain))),
                ("Element", Action::Command(Command::Color(Color::Element))),
            ],
        )?;
        for field in ScalarField::ALL {
            self.add_items(
                color,
                &[(
                    field.label(),
                    Action::Command(Command::Color(Color::Scalar(field, None))),
                )],
            )?;
        }
        representation.append(&PredefinedMenuItem::separator())?;
        representation.append(color)?;
        self.add_items(
            representation,
            &[(
                "Show Representation Settings",
                Action::Panel(SidebarPanel::Representation),
            )],
        )
    }

    fn add_items(&mut self, menu: &Submenu, entries: &[(&str, Action)]) -> muda::Result<()> {
        for &(label, action) in entries {
            let item = MenuItem::new(label, true, None);
            menu.append(&item)?;
            self.actions.insert(item.id().clone(), action);
        }
        Ok(())
    }

    pub(crate) fn sync(&self, app: &AxmolApp, ctx: &egui::Context) {
        sync_check(&self.appearance_window, app.appearance_window.is_open());
        sync_check(&self.sequence_panel, app.sequence_panel.open);
        for (item, mode) in &self.projections {
            sync_check(item, app.cam.projection == *mode);
        }
        for (item, mode) in &self.mouse_modes {
            sync_check(item, app.mouse_mode == *mode);
        }
        for (item, kind) in &self.representations {
            sync_check(item, app.representation_visible(*kind));
        }
        for (item, action) in &self.edit_items {
            let enabled = app.edit_action_enabled(ctx, *action);
            if item.is_enabled() != enabled {
                item.set_enabled(enabled);
            }
        }
        let can_save_linked = app.can_save_linked_session();
        if self.linked_session.is_enabled() != can_save_linked {
            self.linked_session.set_enabled(can_save_linked);
        }
    }
}

fn sync_check(item: &CheckMenuItem, checked: bool) {
    if item.is_checked() != checked {
        item.set_checked(checked);
    }
}

impl AxmolApp {
    pub(crate) fn handle_native_menu(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        while let Some(action) = self.native_menu.as_ref().and_then(|menu| {
            menu.events
                .try_iter()
                .find_map(|event| menu.actions.get(event.id()).copied())
        }) {
            match action {
                Action::Command(Command::Reinitialize(
                    axmol_app::commands::ResetScope::Everything,
                    _,
                )) if rfd::MessageDialog::new()
                    .set_title("Reinitialize everything?")
                    .set_description(
                        "Clear all objects, settings and undo history? This cannot be undone.",
                    )
                    .set_buttons(rfd::MessageButtons::OkCancel)
                    .show()
                    != rfd::MessageDialogResult::Ok => {}
                Action::Command(command) => self.submit(command),
                Action::Representation(kind) => {
                    self.set_representation(kind, !self.representation_visible(kind));
                }
                Action::File(action) => self.menu_file(action, frame),
                Action::ExportImage => self.run_command("export_image"),
                Action::Panel(panel) => self.submit(Command::Panel(Some(panel))),
                Action::Edit(action) => self.pending_edit_actions.push(action.into()),
                Action::ToggleObjects => self.submit(Command::Scene(
                    crate::object_panel::SceneCommand::Panel(!self.object_panel.open),
                )),
                Action::ToggleAppearance => self.submit(Command::Appearance(Appearance::Window(
                    self.appearance_window.toggle(),
                ))),
                Action::ToggleSequence => self.submit(Command::Sequence(SequenceCommand::Panel(
                    !self.sequence_panel.open,
                ))),
                Action::Fit => self.run_command("scene fit"),
                #[cfg(target_os = "windows")]
                Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
            ctx.request_repaint();
        }
        self.update_file_dialog(ctx);
    }

    fn menu_file(&mut self, action: FileAction, frame: &eframe::Frame) {
        let Some(menu) = &mut self.native_menu else {
            return;
        };
        if menu.file_dialog.is_some() {
            return;
        }
        // Without a live parent rfd may fall back to a blocking modal on macOS.
        if let Err(error) = frame.window_handle() {
            self.say(format!("cannot open file dialog: {error}"));
            return;
        }
        menu.file_dialog = Some(file_selection(action, frame, &self.save_name));
    }

    fn update_file_dialog(&mut self, ctx: &egui::Context) {
        let Some(menu) = &mut self.native_menu else {
            return;
        };
        let Some(dialog) = &mut menu.file_dialog else {
            return;
        };
        let waker = Waker::from(Arc::new(DialogWake(ctx.clone())));
        let Poll::Ready(selection) = dialog.as_mut().poll(&mut Context::from_waker(&waker)) else {
            return;
        };
        menu.file_dialog = None;
        let Some(selection) = selection else { return };
        match selection {
            FileSelection::Open(path) => self.submit(Command::Load(path.path())),
            FileSelection::Append(paths) => {
                for path in paths {
                    self.submit(Command::Append(path.path()));
                }
            }
            FileSelection::Topology {
                gromacs,
                topology,
                coordinates,
            } => {
                self.submit(Command::LoadTopology {
                    gromacs,
                    topology: topology.path(),
                    coordinates: coordinates.path(),
                });
            }
            FileSelection::Attach(path) => {
                if let Err(error) = self.attach_trajectory(path.path()) {
                    self.say(format!("trajectory attachment failed: {error}"));
                }
            }
            FileSelection::SaveSession { path, linked } => {
                self.save_session_from_ui(path.path(), linked);
            }
            FileSelection::SavePng(path) => self.save_png_from_ui(path.path()),
        }
    }
}

fn file_selection(action: FileAction, frame: &eframe::Frame, save_name: &str) -> FileDialogFuture {
    let dialog = AsyncFileDialog::new().set_parent(frame);
    let coordinates_dialog = AsyncFileDialog::new().set_parent(frame);
    let save_name = save_name.to_owned();
    Box::pin(async move {
        match action {
            FileAction::Open => dialog
                .set_title("Open Structure, FASTA, SMILES, InChI, Session or Map")
                .pick_file()
                .await
                .map(FileSelection::Open),
            FileAction::Append => dialog
                .set_title("Add Structures, FASTA, SMILES or InChI")
                .pick_files()
                .await
                .map(FileSelection::Append),
            FileAction::OpenGromacs | FileAction::OpenTopology => {
                let gromacs = matches!(action, FileAction::OpenGromacs);
                let (top_label, top_extensions, coord_label, coord_extensions): (_, &[_], _, &[_]) =
                    if gromacs {
                        (
                            "GROMACS topology",
                            &["top", "itp", "gz"],
                            "GRO snapshot",
                            &["gro", "gz"],
                        )
                    } else {
                        (
                            "AMBER or CHARMM topology",
                            &["prmtop", "parm7", "psf", "gz"],
                            "Matching coordinates",
                            &["inpcrd", "rst7", "restrt", "pdb", "ent", "dcd", "gz"],
                        )
                    };
                let topology = dialog
                    .set_title(top_label)
                    .add_filter(top_label, top_extensions)
                    .pick_file()
                    .await?;
                let coordinates = coordinates_dialog
                    .set_title(coord_label)
                    .add_filter(coord_label, coord_extensions)
                    .pick_file()
                    .await?;
                Some(FileSelection::Topology {
                    gromacs,
                    topology,
                    coordinates,
                })
            }
            FileAction::Attach => dialog
                .set_title("Attach Trajectory")
                .pick_file()
                .await
                .map(FileSelection::Attach),
            FileAction::SaveSession | FileAction::SaveLinkedSession => {
                let linked = matches!(action, FileAction::SaveLinkedSession);
                let title = if linked {
                    "Save Linked Session"
                } else {
                    "Save Session"
                };
                dialog
                    .set_title(title)
                    .add_filter("AXMol session", &["axmol"])
                    .set_file_name("session.axmol")
                    .save_file()
                    .await
                    .map(|path| FileSelection::SaveSession { path, linked })
            }
            FileAction::SavePng => dialog
                .add_filter("PNG image", &["png"])
                .set_file_name(save_name)
                .save_file()
                .await
                .map(FileSelection::SavePng),
        }
    })
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code, reason = "muda requires a live, main-thread Win32 HWND")]
fn install_menu(menu: &Menu, cc: &eframe::CreationContext<'_>) -> Result<(), String> {
    use raw_window_handle::RawWindowHandle;

    let handle = cc.window_handle().map_err(|error| error.to_string())?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err("eframe did not provide a Win32 window handle".to_owned());
    };
    // SAFETY: eframe calls the app creator on the window thread with its live
    // root HWND. The app retains the menu for the lifetime of that window.
    unsafe { menu.init_for_hwnd(handle.hwnd.get()) }.map_err(|error| error.to_string())
}
