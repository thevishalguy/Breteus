//! Open windows and workspaces, over a Wayland connection of its own.
use breteus_ui::async_channel::Sender;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, event_created_child, globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry::WlRegistry, wl_seat::WlSeat}};
use wayland_protocols::ext::workspace::v1::client::{ext_workspace_group_handle_v1::ExtWorkspaceGroupHandleV1,
    ext_workspace_handle_v1::{self, ExtWorkspaceHandleV1}, ext_workspace_manager_v1::{self, ExtWorkspaceManagerV1}};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1, zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{zwlr_foreign_toplevel_handle_v1::{self as toplevel, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1}};

#[derive(Clone)]
pub struct Window { handle: ZwlrForeignToplevelHandleV1, seat: WlSeat, conn: Connection, pub app_id: String, pub title: String, pub active: bool, pub minimized: bool,
    /// Maximized or full screen.
    pub large: bool }
#[derive(Clone)]
pub struct Workspace { handle: ExtWorkspaceHandleV1, manager: ExtWorkspaceManagerV1, conn: Connection, pub name: String, pub active: bool }
pub enum Event { Windows(Vec<Window>), Workspaces(Vec<Workspace>), Keys(Keys) }

/// Presses the keys F28 to F35, which the compositor's configuration ties to moving windows between workspaces.
#[derive(Clone)]
pub struct Keys { manager: ZwpVirtualKeyboardManagerV1, seat: WlSeat, conn: Connection, queue: QueueHandle<State> }
impl Keys {
    /// Move the windows of workspace `from` and every later one down by one. `from` counts from 1 and is at least 2.
    pub fn move_down(&self, from: u32) -> std::io::Result<()> {
        use std::{io::Write, os::fd::AsFd};
        let codes: String = (2..=9).map(|n| format!("<K{n}> = {};", n + 8)).collect();
        let symbols: String = (2..=9).map(|n| format!("key <K{n}> {{ [ F{} ] }};", n + 26)).collect();
        let keymap = format!("xkb_keymap {{ xkb_keycodes \"b\" {{ minimum = 8; maximum = 255; {codes} }}; xkb_types \"b\" {{ include \"complete\" }}; xkb_compatibility \"b\" {{ include \"complete\" }}; xkb_symbols \"b\" {{ {symbols} }}; }};\0");
        let path = breteus_ui::gtk::glib::user_runtime_dir().join(format!("breteus-keymap-{}", std::process::id()));
        std::fs::write(&path, "")?;
        let mut file = std::fs::File::options().read(true).write(true).open(&path)?;
        std::fs::remove_file(&path)?;
        file.write_all(keymap.as_bytes())?;
        let board = self.manager.create_virtual_keyboard(&self.seat, &self.queue, ());
        board.keymap(1, file.as_fd(), keymap.len() as u32);
        for state in [1, 0] { board.key(0, from, state); }
        board.destroy();
        self.conn.flush().map_err(std::io::Error::other)
    }
}

impl Window {
    pub fn activate(&self) { self.handle.unset_minimized(); self.handle.activate(&self.seat); let _ = self.conn.flush(); }
    pub fn minimize(&self) { self.handle.set_minimized(); let _ = self.conn.flush(); }
    pub fn same(&self, other: &Self) -> bool { self.handle == other.handle }
    pub fn restore(&self) { self.handle.unset_minimized(); let _ = self.conn.flush(); }
    pub fn close(&self) { self.handle.close(); let _ = self.conn.flush(); }
}
impl Workspace {
    pub fn activate(&self) { self.handle.activate(); self.manager.commit(); let _ = self.conn.flush(); }
}

pub struct State { tx: Sender<Event>, conn: Connection, seat: WlSeat, windows: Vec<Window>, workspaces: Vec<Workspace> }

/// Runs until the compositor goes away.
pub fn watch(tx: Sender<Event>) -> Result<(), Box<dyn std::error::Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let qh = queue.handle();
    let seat: WlSeat = globals.bind(&qh, 1..=7, ())?;
    let _toplevels: ZwlrForeignToplevelManagerV1 = globals.bind(&qh, 1..=3, ())?;
    if let Err(e) = globals.bind::<ExtWorkspaceManagerV1, _, _>(&qh, 1..=1, ()) { eprintln!("workspaces unavailable: {e}"); }
    match globals.bind::<ZwpVirtualKeyboardManagerV1, _, _>(&qh, 1..=1, ()) {
        Ok(manager) => { let _ = tx.send_blocking(Event::Keys(Keys { manager, seat: seat.clone(), conn: conn.clone(), queue: qh.clone() })); }
        Err(e) => eprintln!("workspaces cannot be removed: {e}"),
    }
    let mut state = State { tx, conn: conn.clone(), seat, windows: Vec::new(), workspaces: Vec::new() };
    loop { queue.blocking_dispatch(&mut state)?; }
}

impl State { fn send_windows(&self) { let _ = self.tx.send_blocking(Event::Windows(self.windows.clone())); } }

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WlSeat, ()> for State {
    fn event(_: &mut Self, _: &WlSeat, _: <WlSeat as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ZwpVirtualKeyboardManagerV1, ()> for State {
    fn event(_: &mut Self, _: &ZwpVirtualKeyboardManagerV1, _: <ZwpVirtualKeyboardManagerV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ZwpVirtualKeyboardV1, ()> for State {
    fn event(_: &mut Self, _: &ZwpVirtualKeyboardV1, _: <ZwpVirtualKeyboardV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ExtWorkspaceGroupHandleV1, ()> for State {
    fn event(_: &mut Self, _: &ExtWorkspaceGroupHandleV1, _: <ExtWorkspaceGroupHandleV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(state: &mut Self, _: &ZwlrForeignToplevelManagerV1, event: manager::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let manager::Event::Toplevel { toplevel } = event {
            state.windows.push(Window { handle: toplevel, seat: state.seat.clone(), conn: state.conn.clone(), app_id: String::new(), title: String::new(), active: false, minimized: false, large: false });
        }
    }
    event_created_child!(State, ZwlrForeignToplevelManagerV1, [manager::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ())]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for State {
    fn event(state: &mut Self, handle: &ZwlrForeignToplevelHandleV1, event: toplevel::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use toplevel::Event as E;
        let Some(i) = state.windows.iter().position(|w| &w.handle == handle) else { return };
        let w = &mut state.windows[i];
        match event {
            E::Title { title } => w.title = title,
            E::AppId { app_id } => w.app_id = app_id,
            E::State { state } => {
                let has = |s: toplevel::State| state.chunks_exact(4).any(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]]) == s as u32);
                w.active = has(toplevel::State::Activated);
                w.minimized = has(toplevel::State::Minimized);
                w.large = has(toplevel::State::Maximized) || has(toplevel::State::Fullscreen);
            }
            E::Done => state.send_windows(),
            E::Closed => { state.windows.remove(i); handle.destroy(); state.send_windows(); }
            _ => {}
        }
    }
}

impl Dispatch<ExtWorkspaceManagerV1, ()> for State {
    fn event(state: &mut Self, manager: &ExtWorkspaceManagerV1, event: ext_workspace_manager_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            ext_workspace_manager_v1::Event::Workspace { workspace } =>
                state.workspaces.push(Workspace { handle: workspace, manager: manager.clone(), conn: state.conn.clone(), name: String::new(), active: false }),
            ext_workspace_manager_v1::Event::Done => { let _ = state.tx.send_blocking(Event::Workspaces(state.workspaces.clone())); }
            _ => {}
        }
    }
    event_created_child!(State, ExtWorkspaceManagerV1, [
        ext_workspace_manager_v1::EVT_WORKSPACE_GROUP_OPCODE => (ExtWorkspaceGroupHandleV1, ()),
        ext_workspace_manager_v1::EVT_WORKSPACE_OPCODE => (ExtWorkspaceHandleV1, ()),
    ]);
}

impl Dispatch<ExtWorkspaceHandleV1, ()> for State {
    fn event(state: &mut Self, handle: &ExtWorkspaceHandleV1, event: ext_workspace_handle_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use ext_workspace_handle_v1::{Event as E, State as S};
        let Some(i) = state.workspaces.iter().position(|w| &w.handle == handle) else { return };
        match event {
            E::Name { name } => state.workspaces[i].name = name,
            E::State { state: WEnum::Value(s) } => state.workspaces[i].active = s.contains(S::Active),
            E::Removed => { state.workspaces.remove(i); handle.destroy(); }
            _ => {}
        }
    }
}
