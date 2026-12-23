use super::{is_protected_process, ProcessInfo};
use std::collections::HashSet;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GameMode {
    #[default]
    Auto,
    Manual(u32),
}

#[derive(Debug, Clone, Default)]
pub struct DetectedGame {
    pub pid: u32,
    #[allow(dead_code)]
    pub name: String,
    pub display_name: String,
    pub exe_path: String,
    pub group_pids: HashSet<u32>,
    pub is_manual: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ResourceSplit {
    pub game: Option<DetectedGame>,
    pub game_cpu_pct: f32,
    pub bg_cpu_pct: f32,
    pub game_gpu_pct: f32,
    pub bg_gpu_pct: f32,
    pub game_ram_bytes: u64,
    pub bg_ram_bytes: u64,
    pub self_cpu_pct: f32,
    pub self_ram_bytes: u64,
    pub top_bg_offenders: Vec<ProcessInfo>,
    pub picker_candidates: Vec<ProcessInfo>,
}

pub struct GameDetector {
    mode: GameMode,
    locked_pid: Option<u32>,
}

impl Default for GameDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl GameDetector {
    pub fn new() -> Self {
        Self {
            mode: GameMode::Auto,
            locked_pid: None,
        }
    }

    #[allow(dead_code)]
    pub fn mode(&self) -> GameMode {
        self.mode
    }

    pub fn set_auto(&mut self) {
        self.mode = GameMode::Auto;
        self.locked_pid = None;
    }

    pub fn set_manual(&mut self, pid: u32) {
        self.mode = GameMode::Manual(pid);
        self.locked_pid = Some(pid);
    }

    pub fn analyze(&mut self, processes: &[ProcessInfo], self_pid: u32) -> ResourceSplit {
        let mut active_game_proc: Option<&ProcessInfo> = None;
        let mut is_manual = false;

        match self.mode {
            GameMode::Manual(target_pid) => {
                if let Some(p) = processes.iter().find(|p| p.pid == target_pid) {
                    active_game_proc = Some(p);
                    is_manual = true;
                } else {
                    // Target exited; return to auto mode
                    self.mode = GameMode::Auto;
                    self.locked_pid = None;
                }
            }
            GameMode::Auto => {
                let mut best: Option<(&ProcessInfo, i32)> = None;
                for p in processes {
                    let s = score_game_candidate(p);
                    if s >= 50 && best.map(|(_, bs)| s > bs).unwrap_or(true) {
                        best = Some((p, s));
                    }
                }

                // Alt+Tab stickiness: keep locked game if it is still alive unless a decisively stronger game starts
                if let Some(locked) = self.locked_pid {
                    if let Some(locked_proc) = processes.iter().find(|p| p.pid == locked) {
                        let locked_score = score_game_candidate(locked_proc);
                        match best {
                            Some((bp, bs)) if bp.pid != locked && bs >= locked_score + 25 => {
                                active_game_proc = Some(bp);
                                self.locked_pid = Some(bp.pid);
                            }
                            _ => {
                                active_game_proc = Some(locked_proc);
                            }
                        }
                    } else {
                        self.locked_pid = None;
                    }
                }

                if active_game_proc.is_none() {
                    if let Some((bp, _)) = best {
                        active_game_proc = Some(bp);
                        self.locked_pid = Some(bp.pid);
                    }
                }
            }
        }

        let game = active_game_proc.map(|gp| {
            let group_pids = collect_game_group_pids(gp, processes);
            DetectedGame {
                pid: gp.pid,
                name: gp.name.clone(),
                display_name: clean_process_display_name(&gp.name),
                exe_path: gp.exe_path.clone(),
                group_pids,
                is_manual,
            }
        });

        let mut split = ResourceSplit {
            game,
            ..Default::default()
        };

        let mut bg_list = Vec::new();
        let mut picker = Vec::new();

        for p in processes {
            if p.pid == self_pid {
                split.self_cpu_pct += p.cpu_pct;
                split.self_ram_bytes = split.self_ram_bytes.saturating_add(p.ram_bytes);
                continue;
            }

            let in_game_group = split
                .game
                .as_ref()
                .map(|g| g.group_pids.contains(&p.pid))
                .unwrap_or(false);

            if in_game_group {
                split.game_cpu_pct += p.cpu_pct;
                split.game_gpu_pct += p.gpu_pct;
                split.game_ram_bytes = split.game_ram_bytes.saturating_add(p.ram_bytes);
            } else {
                split.bg_cpu_pct += p.cpu_pct;
                split.bg_gpu_pct += p.gpu_pct;
                split.bg_ram_bytes = split.bg_ram_bytes.saturating_add(p.ram_bytes);

                if !is_protected_process(&p.name, p.pid)
                    && (p.cpu_pct >= 0.2 || p.gpu_pct >= 0.5 || p.ram_bytes >= 80 * 1024 * 1024)
                {
                    bg_list.push(p.clone());
                }
            }

            if !is_protected_process(&p.name, p.pid)
                && (p.has_visible_window || p.has_3d_gpu || p.ram_bytes >= 250 * 1024 * 1024)
            {
                picker.push(p.clone());
            }
        }

        split.game_cpu_pct = split.game_cpu_pct.min(100.0);
        split.bg_cpu_pct = split.bg_cpu_pct.min(100.0);
        split.game_gpu_pct = split.game_gpu_pct.min(100.0);
        split.bg_gpu_pct = split.bg_gpu_pct.min(100.0);

        bg_list.sort_by(|a, b| {
            b.impact_score()
                .partial_cmp(&a.impact_score())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        bg_list.truncate(20);
        split.top_bg_offenders = bg_list;

        picker.sort_by(|a, b| {
            let sa = score_game_candidate(a) as f32 + a.impact_score();
            let sb = score_game_candidate(b) as f32 + b.impact_score();
            sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
        });
        picker.truncate(12);
        split.picker_candidates = picker;

        split
    }
}

pub fn is_non_game_app(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "brave.exe"
            | "opera.exe"
            | "operagx.exe"
            | "vivaldi.exe"
            | "discord.exe"
            | "obs64.exe"
            | "obs32.exe"
            | "code.exe"
            | "cursor.exe"
            | "antigravity.exe"
            | "spotify.exe"
            | "teams.exe"
            | "ms-teams.exe"
            | "slack.exe"
            | "telegram.exe"
            | "whatsapp.exe"
            | "whatsapp.root.exe"
            | "msedgewebview2.exe"
            | "gemini.exe"
            | "notion.exe"
            | "fancontrol.exe"
            | "lghub.exe"
            | "lghub_agent.exe"
            | "lghub_system_tray.exe"
            | "razercentral.exe"
            | "synapse3.exe"
            | "icue.exe"
            | "armourycrate.exe"
            | "powertoys.exe"
            | "everything.exe"
            | "sharex.exe"
            | "streamlabs obs.exe"
            | "mpv.exe"
            | "photos.exe"
            | "microsoft.photos.exe"
            | "winword.exe"
            | "excel.exe"
            | "powerpnt.exe"
            | "outlook.exe"
            | "olk.exe"
            | "onenote.exe"
            | "windowsterminal.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "cmd.exe"
            | "devenv.exe"
            | "taskmgr.exe"
            | "steam.exe"
            | "steamwebhelper.exe"
            | "nvidia overlay.exe"
            | "nvidia share.exe"
            | "nvsphelper64.exe"
            | "gamebar.exe"
            | "gamebarftserver.exe"
            | "rtss.exe"
            | "rtsshooksloader64.exe"
            | "amdow.exe"
            | "radeonsoftware.exe"
            | "overwolf.exe"
            | "medal.exe"
            | "medalencoder.exe"
            | "epicgameslauncher.exe"
            | "battle.net.exe"
            | "eadesktop.exe"
            | "upc.exe"
            | "galaxyclient.exe"
            | "riotclientservices.exe"
            | "applicationframehost.exe"
            | "systemsettings.exe"
            | "snippingtool.exe"
            | "mspaint.exe"
            | "notepad.exe"
            | "vlc.exe"
    )
}

pub fn is_known_game_path(exe_path: &str) -> bool {
    if exe_path.is_empty() {
        return false;
    }
    let lower = exe_path.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        r"\steamapps\common\",
        r"\epic games\",
        r"\xboxgames\",
        r"\gog games\",
        r"\ubisoft game launcher\games\",
        r"\ea games\",
        r"\riot games\",
        r"\battle.net\",
        r"\games\",
    ];
    MARKERS.iter().any(|m| lower.contains(m))
}

pub fn score_game_candidate(p: &ProcessInfo) -> i32 {
    if is_protected_process(&p.name, p.pid) || is_non_game_app(&p.name) {
        return 0;
    }
    let lower_path = p.exe_path.to_ascii_lowercase();
    if lower_path.contains(r"\windowsapps\") && !lower_path.contains(r"\xboxgames\") {
        return 0;
    }
    let mut score = 0i32;
    if p.gpu_pct >= 5.0 || p.vram_bytes >= 450 * 1024 * 1024 {
        score += 40;
    } else if p.has_3d_gpu {
        score += 15;
    }
    if p.has_fullscreen_window {
        score += 30;
    }
    if is_known_game_path(&p.exe_path) {
        score += 35;
    }
    if p.gpu_pct >= 15.0 {
        score += 15;
    }
    if p.cpu_pct >= 8.0 && p.ram_bytes >= 500 * 1024 * 1024 {
        score += 10;
    }
    score
}

fn collect_game_group_pids(game: &ProcessInfo, processes: &[ProcessInfo]) -> HashSet<u32> {
    let mut group = HashSet::new();
    group.insert(game.pid);

    let game_dir = if !game.exe_path.is_empty() {
        Path::new(&game.exe_path)
            .parent()
            .map(|p| p.to_string_lossy().to_ascii_lowercase())
    } else {
        None
    };

    for p in processes {
        if p.pid == game.pid {
            continue;
        }
        if p.parent_pid == game.pid {
            group.insert(p.pid);
            continue;
        }
        if let Some(ref dir) = game_dir {
            if !dir.is_empty()
                && dir.len() > 10
                && !p.exe_path.is_empty()
                && p.exe_path.to_ascii_lowercase().starts_with(dir)
            {
                group.insert(p.pid);
            }
        }
    }

    group
}

pub fn clean_process_display_name(name: &str) -> String {
    let trimmed = name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
        .unwrap_or(name);
    let cleaned = trimmed.replace(['_', '-'], " ");
    if cleaned.is_empty() {
        name.to_string()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc_with(pid: u32, name: &str, path: &str, cpu: f32, gpu: f32, ram_mb: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: 1000,
            name: name.to_string(),
            exe_path: path.to_string(),
            cpu_pct: cpu,
            gpu_pct: gpu,
            ram_bytes: ram_mb * 1024 * 1024,
            vram_bytes: 0,
            has_fullscreen_window: false,
            has_visible_window: true,
            has_3d_gpu: gpu > 0.0,
        }
    }

    #[test]
    fn excludes_browsers_and_detects_game() {
        let mut chrome = proc_with(200, "chrome.exe", r"C:\Program Files\Google\Chrome\chrome.exe", 12.0, 20.0, 1800);
        chrome.has_fullscreen_window = true;
        let mut game = proc_with(
            300,
            "Cyberpunk2077.exe",
            r"D:\SteamLibrary\steamapps\common\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe",
            38.0,
            92.0,
            6200,
        );
        game.has_fullscreen_window = true;
        let mut helper = proc_with(
            301,
            "CrashReporter.exe",
            r"D:\SteamLibrary\steamapps\common\Cyberpunk 2077\bin\x64\CrashReporter.exe",
            1.0,
            0.0,
            120,
        );
        helper.parent_pid = 300;
        let discord = proc_with(400, "Discord.exe", r"C:\Users\me\AppData\Local\Discord\Discord.exe", 4.0, 2.0, 600);

        let procs = vec![chrome, game, helper, discord];
        let mut det = GameDetector::new();
        let split = det.analyze(&procs, 999);
        let g = split.game.expect("game should be detected");
        assert_eq!(g.pid, 300);
        assert!(g.group_pids.contains(&301));
        assert!((split.game_cpu_pct - 39.0).abs() < 0.01);
        assert!((split.bg_cpu_pct - 16.0).abs() < 0.01);
    }

    #[test]
    fn keeps_game_locked_on_alt_tab() {
        let mut det = GameDetector::new();
        let mut game = proc_with(
            500,
            "EldenRing.exe",
            r"C:\Program Files (x86)\Steam\steamapps\common\ELDEN RING\Game\eldenring.exe",
            25.0,
            80.0,
            5000,
        );
        game.has_fullscreen_window = true;
        let split1 = det.analyze(std::slice::from_ref(&game), 999);
        assert_eq!(split1.game.unwrap().pid, 500);

        // User Alt+Tabs away: window no longer fullscreen and GPU temporarily drops
        game.has_fullscreen_window = false;
        game.has_3d_gpu = false;
        game.gpu_pct = 0.0;
        game.cpu_pct = 3.0;
        let split2 = det.analyze(&[game], 999);
        assert_eq!(split2.game.unwrap().pid, 500);
    }

    #[test]
    fn manual_override_tracks_selected_pid() {
        let mut det = GameDetector::new();
        det.set_manual(400);
        let app = proc_with(400, "CustomApp.exe", r"C:\Apps\CustomApp.exe", 5.0, 0.0, 300);
        let split = det.analyze(&[app], 999);
        let g = split.game.expect("manual game should track");
        assert_eq!(g.pid, 400);
        assert!(g.is_manual);
    }

    #[test]
    fn does_not_detect_whatsapp_or_idle_maximized_webview_as_game() {
        let mut whatsapp = proc_with(
            600,
            "WhatsApp.Root.exe",
            r"C:\Program Files\WindowsApps\5319275A.WhatsAppDesktop\WhatsApp.Root.exe",
            0.5,
            0.0,
            220,
        );
        whatsapp.has_fullscreen_window = true;
        whatsapp.has_3d_gpu = true;

        let mut store_app = proc_with(
            601,
            "RandomStoreApp.exe",
            r"C:\Program Files\WindowsApps\SomeVendor.App\RandomStoreApp.exe",
            1.0,
            2.0,
            300,
        );
        store_app.has_fullscreen_window = true;
        store_app.has_3d_gpu = true;

        let mut idle_desktop = proc_with(
            602,
            "SomeElectronApp.exe",
            r"C:\Users\me\AppData\Local\SomeElectronApp\SomeElectronApp.exe",
            1.0,
            0.0,
            350,
        );
        idle_desktop.has_fullscreen_window = true;
        idle_desktop.has_3d_gpu = true;

        let mut det = GameDetector::new();
        let split = det.analyze(&[whatsapp, store_app, idle_desktop], 999);
        assert!(split.game.is_none());
    }
}
