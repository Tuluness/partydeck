use std::error::Error;
use std::path::{Path, PathBuf};

use crate::{handler::Handler, launch::steam_pids, paths::*, util::copy_dir_recursive};

// Makes a folder and sets up Goldberg Steam Emu profile for Steam games
pub fn create_profile(name: &str) -> Result<(), std::io::Error> {
    if PATH_PARTY.join(format!("profiles/{name}")).exists() {
        return Ok(());
    }

    println!("[partydeck] Creating profile {name}");
    let path_profile = PATH_PARTY.join(format!("profiles/{name}"));
    let path_steam = path_profile.join("steam/settings");

    std::fs::create_dir_all(path_profile.join("windata/AppData/Local/Temp"))?;
    std::fs::create_dir_all(path_profile.join("windata/AppData/LocalLow"))?;
    std::fs::create_dir_all(path_profile.join("windata/AppData/Roaming"))?;
    std::fs::create_dir_all(path_profile.join("windata/Documents"))?;
    std::fs::create_dir_all(path_profile.join("windata/Saved Games"))?;
    std::fs::create_dir_all(path_profile.join("windata/Desktop"))?;
    std::fs::create_dir_all(path_profile.join("home/.local/share"))?;
    std::fs::create_dir_all(path_profile.join("home/.config"))?;
    std::fs::create_dir_all(path_steam.clone())?;

    let usersettings = format!("[user::general]\naccount_name={name}");
    std::fs::write(path_steam.join("configs.user.ini"), usersettings)?;

    println!("[partydeck] Profile created successfully");
    Ok(())
}

// Creates the "game save" folder for per-profile game data to go into
pub fn create_profile_gamesave(name: &str, h: &Handler) -> Result<(), Box<dyn Error>> {
    let uid = h.handler_dir_name();
    let path_prof = PATH_PARTY.join("profiles").join(name);
    let path_gamesave = path_prof.join("gamesaves").join(&uid);
    let path_home = path_prof.join("home");
    let path_windata = path_prof.join("windata");

    if path_gamesave.exists() {
        return Ok(());
    }
    println!("[partydeck] Creating game save {} for {}", uid, name);

    std::fs::create_dir_all(&path_gamesave)?;
    
    if let Some(appid) = h.steam_appid && h.use_goldberg {
        let path_exec = path_gamesave.join(&h.exec);
        let path_execdir = path_exec.parent().ok_or_else(|| "couldn't get parent")?;
        if !path_execdir.exists() {
            std::fs::create_dir_all(&path_execdir)?;
        }
        std::fs::write(path_execdir.join("steam_appid.txt"), appid.to_string())?;
    }

    let profile_copy_gamesave = PathBuf::from(&h.path_handler).join("profile_copy_gamesave");
    if profile_copy_gamesave.exists() {
        copy_dir_recursive(&profile_copy_gamesave, &path_gamesave)?;
    }

    let profile_copy_home = PathBuf::from(&h.path_handler).join("profile_copy_home");
    if profile_copy_home.exists() {
        copy_dir_recursive(&profile_copy_home, &path_home)?;
    }

    let profile_copy_windata = PathBuf::from(&h.path_handler).join("profile_copy_windata");
    if profile_copy_windata.exists() {
        copy_dir_recursive(&profile_copy_windata, &path_windata)?;
    }

    println!("[partydeck] Profile save data created successfully");
    Ok(())
}

/// Profile linked to the user's own Steam install
pub const MAIN_STEAM_PROFILE: &str = "My Steam";

/// Adds a profile for the user's own Steam. Only done once, so it stays gone if deleted.
pub fn create_main_steam_profile() -> Result<(), std::io::Error> {
    let marker = PATH_PARTY.join(".main_steam_seeded");
    if marker.exists() || !PATH_HOME.join(".steam/registry.vdf").exists() {
        return Ok(());
    }
    if !scan_profiles().iter().any(|name| steam_home(name) == *PATH_HOME) {
        create_profile(MAIN_STEAM_PROFILE)?;
        let link = PATH_PARTY.join("profiles").join(MAIN_STEAM_PROFILE).join("steam_home");
        if !link.exists() {
            std::os::unix::fs::symlink(&*PATH_HOME, link)?;
        }
    }
    std::fs::write(marker, "")
}

/// Home folder a profile's Steam client runs in. A `steam_home` link in the profile
/// lets it use an existing Steam install instead of its own.
pub fn steam_home(profname: &str) -> PathBuf {
    let path_prof = PATH_PARTY.join("profiles").join(profname);
    std::fs::canonicalize(path_prof.join("steam_home")).unwrap_or_else(|_| path_prof.join("home"))
}

/// Account a profile's Steam client signs in to by itself, if any.
pub fn steam_account(profname: &str) -> Option<String> {
    let registry = std::fs::read_to_string(steam_home(profname).join(".steam/registry.vdf")).ok()?;
    let line = registry.lines().find(|l| l.contains("\"AutoLoginUser\""))?;
    let account = line.split('"').nth(3)?;
    (!account.is_empty()).then(|| account.to_string())
}

/// Profile to suggest for a new player using real Steam accounts: the user's own Steam if
/// it's signed in, then the first one with an account nobody else is using.
pub fn suggest_steam_profile(profiles: &[String], used: &[String]) -> Option<String> {
    let used_accounts: Vec<String> = used.iter().filter_map(|name| steam_account(name)).collect();
    let free = |name: &&String| {
        !used.contains(name) && steam_account(name).is_none_or(|a| !used_accounts.contains(&a))
    };
    let is_main = |name: &&String| steam_home(name) == *PATH_HOME;
    profiles
        .iter()
        .filter(free)
        .find(|name| is_main(name) && steam_account(name).is_some())
        .or_else(|| profiles.iter().filter(free).find(|name| !is_main(name)))
        .cloned()
}

/// Folders a profile's Steam client installs games to, starting with its own.
pub fn steam_libraries(profname: &str) -> Vec<String> {
    let config = steam_home(profname).join(".local/share/Steam/config/libraryfolders.vdf");
    std::fs::read_to_string(config)
        .unwrap_or_default()
        .lines()
        .filter(|l| l.trim_start().starts_with("\"path\""))
        .filter_map(|l| l.split('"').nth(3).map(str::to_string))
        .collect()
}

/// Lets a profile's Steam client install games to a drive or folder. Each profile gets a
/// folder of its own in there, as Steam clients can't safely share one.
pub fn add_steam_library(profname: &str, location: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let home = steam_home(profname);
    let libraries = steam_libraries(profname);
    if libraries.is_empty() {
        return Err("Start Steam with this profile and sign in first.".into());
    }
    if !steam_pids(&home).is_empty() {
        return Err("Steam is running for this profile. Close it first.".into());
    }

    let library = location.join("PartyDeck").join(profname);
    let path = library.to_str().filter(|p| !p.contains(['"', '\\'])).ok_or("Unsupported folder name.")?;
    if libraries.iter().any(|l| l == path) {
        return Err("This profile already stores games there.".into());
    }
    std::fs::create_dir_all(library.join("steamapps"))
        .map_err(|e| format!("Can't write to {}: {e}", location.display()))?;
    // Proton and the Steam runtimes need symlinks, which exFAT and FAT32 don't have
    let link = library.join(".symlink_test");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink("steamapps", &link)
        .map_err(|_| "This drive's format can't hold Steam games on Linux. Use ext4, btrfs or similar.")?;
    std::fs::remove_file(&link)?;

    let entry = format!("\t\"{}\"\n\t{{\n\t\t\"path\"\t\t\"{path}\"\n\t}}\n", libraries.len());
    for file in ["config/libraryfolders.vdf", "steamapps/libraryfolders.vdf"] {
        let file = home.join(".local/share/Steam").join(file);
        let Ok(mut contents) = std::fs::read_to_string(&file) else {
            continue;
        };
        let end = contents.rfind('}').ok_or("Steam's list of storage folders is damaged.")?;
        contents.insert_str(end, &entry);
        std::fs::write(file, contents)?;
    }
    Ok(library)
}

fn name_is_guest(name: &str) -> bool {
    return name.starts_with('.')
}

/// Gets a sorted vector of all saved profiles, excluding temporary guest profiles.
pub fn scan_profiles() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();

    if let Ok(entries) = std::fs::read_dir(PATH_PARTY.join("profiles")) {
        for entry in entries {
            if let Ok(entry) = entry
                && entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false)
                && let Some(name) = entry.file_name().to_str()
                && !name_is_guest(name)
            {
                out.push(name.to_string());
            }
        }
    }

    out.sort();
    out
}

pub fn remove_guest_profiles() -> Result<(), Box<dyn Error>> {
    let path_profiles = PATH_PARTY.join("profiles");
    let entries = std::fs::read_dir(&path_profiles)?;
    for entry in entries.flatten() {
        if !entry.file_type()?.is_dir() {
            continue;
        }

        let name = entry.file_name();
        let name_str = name.to_string_lossy();

        if name_is_guest(&name_str) {
            std::fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

pub static GUEST_NAMES: [&str; 33] = [
    "Blinky", "Pinky", "Inky", "Clyde", "Beatrice", "Battler", "Miyao", "Rena", "Ellie", "Joel",
    "Leon", "Ada", "Madeline", "Theo", "Yokatta", "Wyrm", "Brodiee", "Supreme", "Conk", "Gort",
    "Lich", "Smores", "Canary", "Trico", "Yorda", "Wander", "Agro", "Jak", "Daxter", "Soap",
    "Ghost", "Tomi", "Masaki",
];
