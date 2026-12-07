//! Opening a ctrl-clicked link is the app's job: bevy_code_editor only triggers
//! `OpenLinkRequested`. The examples hand the URL to the platform's
//! default handler, never through a shell. Shared through `#[path]`.

use bevy::prelude::*;
use bevy_code_editor::plugin::links::OpenLinkRequested;

pub fn open_link(trigger: On<OpenLinkRequested>) {
    let url = trigger.event().url.as_str();
    #[cfg(target_os = "macos")]
    let (program, args) = ("open", vec![url]);
    // Not `cmd /C start`: cmd.exe would run what follows a `&` in the URL.
    #[cfg(target_os = "windows")]
    let (program, args) = ("rundll32", vec!["url.dll,FileProtocolHandler", url]);
    #[cfg(all(unix, not(target_os = "macos")))]
    let (program, args) = ("xdg-open", vec![url]);
    if let Err(err) = std::process::Command::new(program).args(args).spawn() {
        warn!("could not open {url}: {err}");
    }
}
