//! The identity every VectorCraft OS window carries: the main window (`main.rs`), the runtime's
//! windows (`InstallSpec::app_id`) and the extra windows built with [`builder`], so docks show the
//! VectorCraft icon on them and Wayland compositors' window rules can match them. Without one the
//! app id is empty.
//!
//! The identity and the version are selected once, by the desktop app, before any window or UI
//! service exists ([`select_identity`], [`set_version`]). A library user (the web build, a test)
//! gets the stable identity and this crate's own version.

/// The app id every OS window of this build carries (Linux `.desktop`/icon names and Wayland rules
/// match it).
///
/// The fork's own identity: it shares nothing with the upstream app, so both stay installed and run apart.
pub const APP_ID: &str = if BETA { "com.cybershenyi.vectorcraft.beta" } else { "com.cybershenyi.vectorcraft" };

/// The craft-settings app id, which the runtime keys a theme's `[apps.<id>]` pins on: independent of the
/// upstream installation. The beta keeps its existing theme settings.
pub const SETTINGS_APP_ID: &str = if BETA { "vectorcraft-cybershenyi" } else { "vectornohelp" };

/// Whether this is a beta build (`VECTORCRAFT_BETA=1` at build time). A beta carries its own window,
/// bundle and settings identity, so it runs beside the formal build of the same code.
pub const BETA: bool = option_env!("VECTORCRAFT_BETA").is_some();

/// The preferences folder beside the platform's application-support folder.
pub const PREFS_FOLDER: &str = if BETA { "VectorCraft-cybershenyi Beta" } else { "VectorCraft-cybershenyi" };

/// The preferences folder for platforms that name it in lowercase (`~/.config`).
pub const PREFS_FOLDER_LOWER: &str = if BETA { "vectorcraft-cybershenyi-beta" } else { "vectorcraft-cybershenyi" };

/// The package, macOS bundle and Linux archive identity of a nightly-v1 build; the window and the
/// Windows AUMID end in `.nightly-v1` instead (see [`NIGHTLY_APP_ID`]), so the two stay apart.
pub const NIGHTLY_PACKAGE_ID: &str = "ai.storyteller.vectorcraft.nightly";

/// The window, Dock and Wayland id of a nightly-v1 build.
pub const NIGHTLY_APP_ID: &str = "ai.storyteller.vectorcraft.nightly-v1";

/// Stable's name; `nightly`'s differs so the two are told apart in the Dock, the taskbar and menus.
/// The fork's own name keeps it apart from the upstream app's.
pub const APP_NAME: &str = if BETA { "VectorNoHelp Beta" } else { "VectorNoHelp" };
const CHINESE_NAME: &str = if BETA { "Vector不求人 Beta" } else { "Vector不求人" };
pub const NIGHTLY_APP_NAME: &str = "VectorCraft Nightly";

/// Immutable startup identity. The desktop selects it before any UI or runtime service is created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchIdentity {
    Stable,
    NightlyV1,
}

/// 0: not selected yet (stable), 1: stable, 2: nightly.
static IDENTITY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Selects the identity once; a second selection is an error rather than a silent change.
pub fn select_identity(identity: LaunchIdentity) -> Result<(), String> {
    let value = match identity {
        LaunchIdentity::Stable => 1,
        LaunchIdentity::NightlyV1 => 2,
    };
    IDENTITY
        .compare_exchange(0, value, std::sync::atomic::Ordering::AcqRel, std::sync::atomic::Ordering::Acquire)
        .map(|_| ())
        .map_err(|_| "the window launch identity was already selected".to_string())
}

pub fn identity() -> LaunchIdentity {
    if IDENTITY.load(std::sync::atomic::Ordering::Acquire) == 2 { LaunchIdentity::NightlyV1 } else { LaunchIdentity::Stable }
}

pub const fn id_for(identity: LaunchIdentity) -> &'static str {
    match identity {
        LaunchIdentity::Stable => APP_ID,
        LaunchIdentity::NightlyV1 => NIGHTLY_APP_ID,
    }
}

pub fn app_id() -> &'static str {
    id_for(identity())
}

pub const fn name_for(identity: LaunchIdentity) -> &'static str {
    match identity {
        LaunchIdentity::Stable => APP_NAME,
        LaunchIdentity::NightlyV1 => NIGHTLY_APP_NAME,
    }
}

pub fn name() -> &'static str {
    localized_name(identity(), crate::i18n::current())
}

fn localized_name(identity: LaunchIdentity, lang: crate::i18n::Lang) -> &'static str {
    use crate::i18n::LangExt as _;
    if identity == LaunchIdentity::Stable && lang.code().starts_with("zh") { CHINESE_NAME } else { name_for(identity) }
}

/// Whether the stable services (the updater, the control channel, the shared suite state) may run.
pub const fn stable_services_for(identity: LaunchIdentity) -> bool {
    matches!(identity, LaunchIdentity::Stable)
}

pub fn stable_services_allowed() -> bool {
    stable_services_for(identity())
}

/// The version the build was made with: the exact feed identity on a nightly, the package version
/// on a stable build (the host app hands it over from its build script).
static VERSION: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// Sets the version once; a second call is an error rather than a silent change.
pub fn set_version(version: &'static str) -> Result<(), String> {
    if version.is_empty() {
        return Err("the built version is empty".to_string());
    }
    VERSION.set(version).map_err(|_| "the built version was already selected".to_string())
}

pub fn version() -> &'static str {
    VERSION.get().copied().unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// A builder for an extra OS window, carrying [`app_id`].
pub fn builder() -> egui::ViewportBuilder {
    egui::ViewportBuilder::default().with_app_id(app_id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_name_follows_the_interface_language() {
        use crate::i18n::{Lang, LangExt as _};
        let zh = Lang::from_code("zh-hans").unwrap();
        assert_eq!(localized_name(LaunchIdentity::Stable, zh), if BETA { "Vector不求人 Beta" } else { "Vector不求人" });
        assert_eq!(localized_name(LaunchIdentity::Stable, Lang::EN), if BETA { "VectorNoHelp Beta" } else { "VectorNoHelp" });
        assert_eq!(localized_name(LaunchIdentity::NightlyV1, zh), NIGHTLY_APP_NAME);
    }

    #[test]
    fn the_nightly_identity_is_distinct_and_never_enables_stable_services() {
        assert_eq!(id_for(LaunchIdentity::Stable), APP_ID);
        assert_ne!(id_for(LaunchIdentity::NightlyV1), APP_ID);
        assert_ne!(name_for(LaunchIdentity::Stable), name_for(LaunchIdentity::NightlyV1));
        assert!(stable_services_for(LaunchIdentity::Stable));
        assert!(!stable_services_for(LaunchIdentity::NightlyV1));
    }

    #[test]
    fn the_two_nightly_ids_are_the_contract_ones() {
        // The package and bundle identity ends in `.nightly`; the window and AUMID in `.nightly-v1`.
        assert_eq!(id_for(LaunchIdentity::NightlyV1), NIGHTLY_APP_ID);
        assert!(NIGHTLY_PACKAGE_ID.ends_with(".nightly"), "{NIGHTLY_PACKAGE_ID}");
        assert_eq!(NIGHTLY_APP_ID.strip_suffix("-v1"), Some(NIGHTLY_PACKAGE_ID), "the window id is the package id plus -v1");
        // The packaging publishes the same package id.
        let plist = include_str!("../../../packaging/macos/nightly_plist.py");
        assert_eq!(assigned(plist, "IDENTIFIER", false), Some(NIGHTLY_PACKAGE_ID), "nightly_plist.py");
        let lib = include_str!("../../../packaging/macos/nightly-lib.sh");
        assert_eq!(assigned(lib, "MAC_NIGHTLY_ID", true), Some(NIGHTLY_PACKAGE_ID), "nightly-lib.sh");
    }

    /// The value of the last uncommented top-level `name = value` or `name=value` line, with one pair of
    /// single or double quotes removed and a trailing `#` comment after the value ignored. With `shell`, a `#`
    /// after a closing quote starts a comment only when whitespace comes before it; Python needs no whitespace.
    fn assigned<'a>(source: &'a str, name: &str, shell: bool) -> Option<&'a str> {
        source
            .lines()
            .filter_map(|line| {
                let rest = line.strip_prefix(name)?.trim_start().strip_prefix('=')?.trim();
                let quoted = ['\'', '"'].iter().find_map(|q| {
                    let inner = rest.strip_prefix(*q)?;
                    let end = inner.find(*q)?;
                    let after = &inner[end + 1..];
                    let comment = (!shell || after.starts_with(char::is_whitespace)) && after.trim_start().starts_with('#');
                    (after.trim().is_empty() || comment).then(|| &inner[..end])
                });
                let bare = rest.split_once(" #").map_or(rest, |(value, _)| value.trim_end());
                Some(quoted.unwrap_or(bare))
            })
            .next_back()
    }

    #[test]
    fn assigned_reads_the_active_line_in_either_quote_style() {
        for shell in [false, true] {
            assert_eq!(assigned("# ID='old'\nID=\"new\"\n", "ID", shell), Some("new"));
            assert_eq!(assigned("ID = 'a'\n", "ID", shell), Some("a"));
            assert_eq!(assigned("IDX='a'\n", "ID", shell), None);
            assert_eq!(assigned("ID = 'a'  # bundle ID\n", "ID", shell), Some("a"));
            assert_eq!(assigned("ID=\"a\" # bundle ID\n", "ID", shell), Some("a"));
            assert_eq!(assigned("ID=a # bundle ID\n", "ID", shell), Some("a"));
        }
        // In Python a `#` right after the closing quote starts a comment; in a shell it is part of the word.
        assert_eq!(assigned("ID='a'#b\n", "ID", false), Some("a"));
        assert_eq!(assigned("ID='a'#b\n", "ID", true), Some("'a'#b"));
    }

    #[test]
    fn the_settings_app_id_is_separate_for_each_channel() {
        assert_eq!(SETTINGS_APP_ID, if BETA { "vectorcraft-cybershenyi" } else { "vectornohelp" });
        assert_ne!(SETTINGS_APP_ID, APP_ID);
        assert_ne!(SETTINGS_APP_ID, id_for(LaunchIdentity::NightlyV1));
    }

    #[test]
    fn unselected_windows_carry_the_stable_app_id() {
        assert_eq!(builder().app_id.as_deref(), Some(APP_ID));
    }

    #[test]
    fn only_a_non_empty_version_is_kept() {
        assert!(set_version("").is_err());
    }
}
