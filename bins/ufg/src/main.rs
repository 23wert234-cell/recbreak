//! ufg — client binary (SPEC.md 1.1): window plus the app shell.
#![forbid(unsafe_code)]

use bevy::app::{App, AppExit};
use bevy::prelude::DefaultPlugins;

fn main() -> AppExit {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    ufg::install_shell(&mut app);
    app.run()
}
