#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;
#[cfg(target_os = "linux")]
mod linux_probe;
use nsh_core::prelude::*;

#[component]
fn DesktopApp() -> impl IntoElement {
    nsh_core::element::desktop::window()
        .id("main")
        .attributes(precept_ui::material::window_attributes)
        .content(precept_ui::app)
        .into_element()
}

#[component]
fn DesktopPreview() -> impl IntoElement {
    nsh_core::element::desktop::window()
        .id("main")
        .content(precept_ui::brand_preview::brand_preview)
        .into_element()
}

/// The saved appearance's window backdrop (read before the window is made,
/// which decides whether composition allows a backdrop; see `precept_ui::material`).
fn saved_backdrop() -> Option<nsh_core::desktop::Backdrop> {
    precept_ui_client::settings::load_settings().and_then(|saved| {
        let mut m = precept_ui_core::Model::loading();
        saved.apply(&mut m, Default::default());
        m.translucency()
            .map(|_| precept_ui::material::backdrop_for_material(m.material))
    })
}

fn main() -> impl std::process::Termination {
    precept_ui::PROBE_STARTED
        .set(std::time::Instant::now())
        .ok();
    let preview = match precept_ui::brand_preview::configure() {
        Ok(value) => value,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    if !preview {
        precept_ui::PERSIST_SETTINGS.store(true, std::sync::atomic::Ordering::Relaxed);
        precept_ui::INPUTS
            .set(precept_ui_client::native::Inputs::parse())
            .ok();
    }
    #[cfg(target_os = "linux")]
    linux_probe::install();
    let mut title = String::from("Precept — local console");
    if std::env::var_os("PRECEPT_UI_PROBE").is_some()
        && let Ok(id) = std::env::var("PRECEPT_UI_PROBE_ID")
        && id.len() == 16
        && id.bytes().all(|c| c.is_ascii_hexdigit())
    {
        title.push_str(&format!(" [{id}]"));
    }
    platform::run_app(
        platform::AppSource::Rust(if preview {
            platform::Root::of::<DesktopPreview>()
                .main_window(precept_ui::brand_preview::window_options())
        } else {
            platform::Root::of::<DesktopApp>().main_window(precept_ui::material::main_window(
                precept_ui::brand_preview::window_options(),
                saved_backdrop(),
            ))
        }),
        platform::AppOptions {
            title,
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            app_id: "org.precept.operator".into(),
            size: precept_ui::brand_preview::default_size(),
            storage: Some(precept_ui::ephemeral_storage()),
            cache: platform::CacheOptions::off(),
            ..Default::default()
        },
    )
}
