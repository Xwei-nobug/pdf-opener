#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use base64::Engine;
use md5::Digest;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::hash_map::DefaultHasher,
    env, fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    process::Command,
};
use tauri::AppHandle;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

const PROG_ID: &str = "PdfOpener.PDF";
const GITHUB_URL: &str = "https://github.com/Xwei-nobug/pdf-opener";
const EXE_NAME: &str = "PdfOpener.exe";
const USER_CHOICE: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.pdf\UserChoice";
const PDF_CLASS: &str = r"Software\Classes\.pdf";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppEntry {
    id: String,
    name: String,
    desc: String,
    path: String,
    mark: String,
    color: String,
    custom: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UserChoiceBackup {
    prog_id: String,
    hash: String,
}

/// 「软件选择」界面里的条目：在原有程序信息上附带是否显示在选择框中。
#[derive(Debug, Clone, Serialize)]
struct PickerApp {
    #[serde(flatten)]
    app: AppEntry,
    enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Config {
    #[serde(default)]
    custom_apps: Vec<AppEntry>,
    #[serde(default)]
    previous_default: Option<String>,
    #[serde(default)]
    previous_user_choice: Option<UserChoiceBackup>,
    /// 第一次接管时原 PDF 程序的 ProgID、类型名与图标，后续接管始终沿用，
    /// 保证资源管理器里的文件图标和「类型」列不被本程序改变。
    #[serde(default)]
    original_prog_id: Option<String>,
    #[serde(default)]
    original_type_name: Option<String>,
    #[serde(default)]
    original_icon: Option<String>,
    /// 用户在「软件选择」界面里取消勾选的程序（按 id），不再出现在选择框。
    #[serde(default)]
    disabled_apps: Vec<String>,
    /// 用户拖动排序后的程序 id 顺序，靠前的显示在选择框最前。
    #[serde(default)]
    app_order: Vec<String>,
}

/* ------------------------------------------------------------------ config */

fn config_path() -> PathBuf {
    let base = env::var("APPDATA")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_default();
    PathBuf::from(base).join("PdfOpener").join("config.json")
}

fn load_config() -> Config {
    fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_config(cfg: &Config) -> Result<(), String> {
    let p = config_path();
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(p, serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

fn install_dir() -> PathBuf {
    let base = env::var("LOCALAPPDATA")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_default();
    PathBuf::from(base).join("PdfOpener")
}

/* ------------------------------------------------------------------ detect */

fn expand(s: &str) -> String {
    let mut out = s.to_string();
    for (key, val) in [
        ("%LOCALAPPDATA%", env::var("LOCALAPPDATA").ok()),
        ("%APPDATA%", env::var("APPDATA").ok()),
        ("%ProgramFiles%", env::var("ProgramFiles").ok()),
        ("%ProgramFiles(x86)%", env::var("ProgramFiles(x86)").ok()),
        ("%USERPROFILE%", env::var("USERPROFILE").ok()),
    ] {
        if let Some(v) = val {
            out = out.replace(key, &v);
        }
    }
    out
}

fn glob_first(pattern: &str) -> Option<PathBuf> {
    glob::glob(pattern)
        .ok()?
        .filter_map(Result::ok)
        .find(|p| p.is_file())
}

fn registry_display_icons(keyword: &str) -> Vec<String> {
    let roots = vec![
        (
            RegKey::predef(HKEY_CURRENT_USER),
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            RegKey::predef(HKEY_LOCAL_MACHINE),
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            RegKey::predef(HKEY_LOCAL_MACHINE),
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ];
    let kw = keyword.to_lowercase();
    let mut found = Vec::new();
    for (root, path) in roots {
        let key = match root.open_subkey(path) {
            Ok(k) => k,
            Err(_) => continue,
        };
        for sub in key.enum_keys().filter_map(Result::ok) {
            if let Ok(item) = key.open_subkey(&sub) {
                let name: String = item.get_value("DisplayName").unwrap_or_default();
                if !name.to_lowercase().contains(&kw) {
                    continue;
                }
                let icon: String = item.get_value("DisplayIcon").unwrap_or_default();
                if !icon.trim().is_empty() {
                    found.push(icon);
                }
            }
        }
    }
    found
}

fn registry_install_locations(keyword: &str) -> Vec<String> {
    let roots = vec![
        (
            RegKey::predef(HKEY_CURRENT_USER),
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            RegKey::predef(HKEY_LOCAL_MACHINE),
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            RegKey::predef(HKEY_LOCAL_MACHINE),
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ];
    let kw = keyword.to_lowercase();
    let mut found = Vec::new();
    for (root, path) in roots {
        let key = match root.open_subkey(path) {
            Ok(k) => k,
            Err(_) => continue,
        };
        for sub in key.enum_keys().filter_map(Result::ok) {
            if let Ok(item) = key.open_subkey(&sub) {
                let name: String = item.get_value("DisplayName").unwrap_or_default();
                if !name.to_lowercase().contains(&kw) {
                    continue;
                }
                let loc: String = item.get_value("InstallLocation").unwrap_or_default();
                if !loc.trim().is_empty() {
                    found.push(loc);
                }
            }
        }
    }
    found
}

fn find_exe(keyword: &str, names: &[&str], patterns: &[&str]) -> Option<PathBuf> {
    for pat in patterns {
        if let Some(p) = glob_first(&expand(pat)) {
            return Some(p);
        }
    }
    for icon in registry_display_icons(keyword) {
        let raw = icon.trim().trim_matches('"');
        let candidate = raw.split(',').next().unwrap_or("").trim();
        if candidate.to_lowercase().ends_with(".exe") {
            let p = PathBuf::from(candidate);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    for loc in registry_install_locations(keyword) {
        let base = loc.replace('\\', "/");
        for name in names {
            let pat = format!("{}/**/{}", base.trim_end_matches('/'), name);
            if let Some(p) = glob_first(&pat) {
                return Some(p);
            }
        }
    }
    None
}

/// 按用户保存的顺序排列：在 app_order 里的按索引靠前，其余保持扫描顺序。
fn apply_app_order(list: Vec<AppEntry>, cfg: &Config) -> Vec<AppEntry> {
    if cfg.app_order.is_empty() {
        return list;
    }
    let base = cfg.app_order.len() as i64;
    let mut tagged: Vec<(usize, AppEntry)> = list.into_iter().enumerate().collect();
    tagged.sort_by_key(|(i, a)| match cfg.app_order.iter().position(|id| id == &a.id) {
        Some(p) => p as i64,
        None => base + *i as i64,
    });
    tagged.into_iter().map(|(_, a)| a).collect()
}

/// 选择框里实际显示的程序（排除用户隐藏的条目）。
fn detect_apps(cfg: &Config) -> Vec<AppEntry> {
    detected_apps_raw(cfg)
        .into_iter()
        .filter(|a| !cfg.disabled_apps.contains(&a.id))
        .collect()
}

/// 所有已识别的程序，供「软件选择」界面展示与勾选。
fn detected_apps_raw(cfg: &Config) -> Vec<AppEntry> {
    let mut out = Vec::new();

    if let Some(p) = find_exe(
        "wps office",
        &["wpspdf.exe"],
        &[
            r"D:/金山WPS/WPS Office/*/office6/wpspdf.exe",
            r"%LOCALAPPDATA%/Kingsoft/WPS Office/*/office6/wpspdf.exe",
            r"%ProgramFiles%/WPS Office/*/office6/wpspdf.exe",
            r"%ProgramFiles(x86)%/WPS Office/*/office6/wpspdf.exe",
        ],
    ) {
        out.push(AppEntry {
            id: "wps".into(),
            name: "WPS Office".into(),
            desc: "PDF 阅读、批注与编辑".into(),
            path: p.to_string_lossy().into_owned(),
            mark: "W".into(),
            color: "#2f6bff".into(),
            custom: false,
        });
    }

    if let Some(p) = find_exe(
        "知云",
        &["ZhiYunTranslator.exe"],
        &[
            r"D:/知云文献翻译/ZhiyunTranslator/ZhiYunTranslator.exe",
            r"%ProgramFiles%/知云文献翻译/ZhiyunTranslator/ZhiYunTranslator.exe",
            r"%LOCALAPPDATA%/知云文献翻译/ZhiyunTranslator/ZhiYunTranslator.exe",
        ],
    ) {
        out.push(AppEntry {
            id: "zhiyun".into(),
            name: "知云文献翻译".into(),
            desc: "划词翻译 · 学术阅读".into(),
            path: p.to_string_lossy().into_owned(),
            mark: "知".into(),
            color: "#0ea5a4".into(),
            custom: false,
        });
    }

    if let Some(p) = find_exe(
        "zotero",
        &["zotero.exe"],
        &[
            r"D:/Zotero/zotero.exe",
            r"%ProgramFiles%/Zotero/zotero.exe",
            r"%LOCALAPPDATA%/Zotero/Zotero/zotero.exe",
        ],
    ) {
        out.push(AppEntry {
            id: "zotero".into(),
            name: "Zotero".into(),
            desc: "文献管理与 PDF 批注".into(),
            path: p.to_string_lossy().into_owned(),
            mark: "Z".into(),
            color: "#d8453b".into(),
            custom: false,
        });
    }

    if let Some(p) = find_exe(
        "小绿鲸",
        &[
            "小绿鲸英文文献阅读器.exe",
            "xljsci.exe",
            "xiaolvjing.exe",
        ],
        &[
            r"D:/小绿鲸/xljsci/小绿鲸英文文献阅读器.exe",
            r"D:/小绿鲸/xljsci/*.exe",
            r"%LOCALAPPDATA%/Programs/小绿鲸/xljsci/*.exe",
            r"%ProgramFiles%/小绿鲸/xljsci/*.exe",
        ],
    ) {
        out.push(AppEntry {
            id: "xlj".into(),
            name: "小绿鲸".into(),
            desc: "英文文献阅读与翻译".into(),
            path: p.to_string_lossy().into_owned(),
            mark: "鲸".into(),
            color: "#16a34a".into(),
            custom: false,
        });
    }

    if let Some(p) = find_exe(
        "adobe acrobat",
        &["Acrobat.exe", "AcroRd32.exe"],
        &[
            r"%ProgramFiles%/Adobe/Acrobat DC/Acrobat/Acrobat.exe",
            r"%ProgramFiles(x86)%/Adobe/Acrobat DC/Acrobat/Acrobat.exe",
            r"%ProgramFiles(x86)%/Adobe/Acrobat Reader DC/Reader/AcroRd32.exe",
        ],
    ) {
        out.push(AppEntry {
            id: "adobe".into(),
            name: "Adobe Acrobat".into(),
            desc: "PDF 阅读、批注与编辑".into(),
            path: p.to_string_lossy().into_owned(),
            mark: "A".into(),
            color: "#e11d48".into(),
            custom: false,
        });
    }

    if let Some(p) = find_exe(
        "foxit",
        &["FoxitPDFReader.exe", "Foxit Reader.exe"],
        &[
            r"%ProgramFiles%/Foxit Software/Foxit PDF Reader/FoxitPDFReader.exe",
            r"%ProgramFiles(x86)%/Foxit Software/Foxit PDF Reader/FoxitPDFReader.exe",
        ],
    ) {
        out.push(AppEntry {
            id: "foxit".into(),
            name: "Foxit PDF Reader".into(),
            desc: "轻量 PDF 阅读".into(),
            path: p.to_string_lossy().into_owned(),
            mark: "F".into(),
            color: "#f97316".into(),
            custom: false,
        });
    }

    if let Some(p) = find_exe(
        "sumatrapdf",
        &["SumatraPDF.exe"],
        &[
            r"%LOCALAPPDATA%/SumatraPDF/SumatraPDF.exe",
            r"%ProgramFiles%/SumatraPDF/SumatraPDF.exe",
            r"%ProgramFiles(x86)%/SumatraPDF/SumatraPDF.exe",
        ],
    ) {
        out.push(AppEntry {
            id: "sumatra".into(),
            name: "SumatraPDF".into(),
            desc: "极简 PDF 阅读器".into(),
            path: p.to_string_lossy().into_owned(),
            mark: "S".into(),
            color: "#0ea5e9".into(),
            custom: false,
        });
    }

    if let Some(p) = find_exe(
        "pdf-xchange",
        &["PDFXEdit.exe"],
        &[
            r"%ProgramFiles%/Tracker Software/PDF Editor/PDFXEdit.exe",
            r"%ProgramFiles(x86)%/Tracker Software/PDF Editor/PDFXEdit.exe",
        ],
    ) {
        out.push(AppEntry {
            id: "pdfxchange".into(),
            name: "PDF-XChange".into(),
            desc: "PDF 阅读与标注".into(),
            path: p.to_string_lossy().into_owned(),
            mark: "X".into(),
            color: "#8b5cf6".into(),
            custom: false,
        });
    }

    if let Some(p) = find_exe(
        "microsoft edge",
        &["msedge.exe"],
        &[
            r"%ProgramFiles(x86)%/Microsoft/Edge/Application/msedge.exe",
            r"%ProgramFiles%/Microsoft/Edge/Application/msedge.exe",
        ],
    ) {
        out.push(AppEntry {
            id: "edge".into(),
            name: "Microsoft Edge".into(),
            desc: "系统自带 PDF 阅读".into(),
            path: p.to_string_lossy().into_owned(),
            mark: "E".into(),
            color: "#0284c7".into(),
            custom: false,
        });
    }

    out.extend(cfg.custom_apps.iter().cloned());
    apply_app_order(out, cfg)
}

/* --------------------------------------------- 软件选择：系统候选程序扫描 */

fn app_id_from_path(path: &str) -> String {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    format!("custom-{:x}", hasher.finish())
}

fn parse_command_exe(cmd: &str) -> Option<PathBuf> {
    let s = cmd.trim();
    let raw = if let Some(rest) = s.strip_prefix('"') {
        rest.split('"').next()?
    } else {
        s.split_whitespace().next()?
    };
    let p = PathBuf::from(raw.trim().trim_matches('"'));
    if !p.extension().map(|e| e.eq_ignore_ascii_case("exe")).unwrap_or(false) {
        return None;
    }
    p.is_file().then_some(p)
}

fn is_system_tool(path: &Path) -> bool {
    let n = path
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    matches!(
        n.as_str(),
        "rundll32.exe"
            | "openwith.exe"
            | "systemsettings.exe"
            | "pdf-opener.exe"
            | "pdfopener.exe"
            | "explorer.exe"
    )
}

fn candidate_mark(name: &str, index: usize) -> (String, String) {
    let colors = [
        "#2f6bff", "#0ea5a4", "#d8453b", "#16a34a", "#8b5cf6", "#f97316",
        "#0284c7", "#e11d48",
    ];
    let mark = name.chars().find(|c| !c.is_whitespace()).unwrap_or('?').to_string();
    (mark, colors[index % colors.len()].to_string())
}

/// 从注册表读取「能打开 PDF 的其他程序」：.pdf 的 OpenWithProgids、
/// 以及 Applications 下声明 SupportedTypes 含 .pdf 的条目。
fn system_pdf_candidates(cfg: &Config) -> Vec<AppEntry> {
    let mut out: Vec<AppEntry> = Vec::new();
    let mut seen: Vec<String> = detected_apps_raw(cfg)
        .iter()
        .map(|a| a.path.to_lowercase())
        .collect();

    let mut prog_ids: Vec<String> = Vec::new();
    let open_with_keys = [
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.pdf\OpenWithProgids"),
        (HKEY_CURRENT_USER, r"Software\Classes\.pdf\OpenWithProgids"),
        (HKEY_LOCAL_MACHINE, r"Software\Classes\.pdf\OpenWithProgids"),
    ];
    for (hive, key) in open_with_keys {
        if let Ok(k) = RegKey::predef(hive).open_subkey(key) {
            for (name, _) in k.enum_values().flatten() {
                if !name.is_empty() && !prog_ids.contains(&name) {
                    prog_ids.push(name);
                }
            }
        }
    }

    let mut raw: Vec<(String, String)> = Vec::new(); // (显示名, 命令行)

    for prog in prog_ids {
        if prog.eq_ignore_ascii_case(PROG_ID) || prog.starts_with("PdfOpener") {
            continue;
        }
        let mut friendly: Option<String> = None;
        let mut command: Option<String> = None;
        for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            let base = RegKey::predef(hive);
            let key = format!(r"Software\Classes\{}", prog);
            if let Ok(k) = base.open_subkey(&key) {
                if friendly.is_none() {
                    friendly = k.get_value::<String, _>("").ok().filter(|s| !s.is_empty());
                }
                if command.is_none() {
                    command = base
                        .open_subkey(format!(r"{}\shell\open\command", key))
                        .ok()
                        .and_then(|c| c.get_value::<String, _>("").ok());
                }
            }
        }
        if let Some(cmd) = command {
            let name = friendly
                .or_else(|| Some(prog.clone()))
                .unwrap_or_else(|| prog.clone());
            raw.push((name, cmd));
        }
    }

    // Applications 下明确声明支持 PDF 的程序。
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let base = RegKey::predef(hive);
        if let Ok(apps) = base.open_subkey(r"Software\Classes\Applications") {
            for exe_name in apps.enum_keys().flatten().take(400) {
                let lower = exe_name.to_lowercase();
                let supported = format!(
                    r"Software\Classes\Applications\{}\SupportedTypes",
                    exe_name
                );
                let has_pdf = base
                    .open_subkey(&supported)
                    .ok()
                    .map(|k| {
                        k.enum_values()
                            .flatten()
                            .any(|(n, _)| n.eq_ignore_ascii_case(".pdf"))
                    })
                    .unwrap_or(false);
                if !has_pdf && !lower.contains("pdf") {
                    continue;
                }
                let cmd = base
                    .open_subkey(format!(
                        r"Software\Classes\Applications\{}\shell\open\command",
                        exe_name
                    ))
                    .ok()
                    .and_then(|c| c.get_value::<String, _>("").ok());
                if let Some(c) = cmd {
                    let label = base
                        .open_subkey(format!(r"Software\Classes\Applications\{}", exe_name))
                        .ok()
                        .and_then(|k| k.get_value::<String, _>("ApplicationName").ok())
                        .unwrap_or_else(|| exe_name.clone());
                    raw.push((label, c));
                }
            }
        }
    }

    for (name, cmd) in raw {
        let Some(exe) = parse_command_exe(&cmd) else { continue };
        if is_system_tool(&exe) {
            continue;
        }
        let path = exe.to_string_lossy().into_owned();
        let norm = path.to_lowercase();
        if seen.contains(&norm) {
            continue;
        }
        seen.push(norm.clone());
        let idx = out.len();
        let (mark, color) = candidate_mark(&name, idx);
        let short: String = name.chars().take(28).collect();
        out.push(AppEntry {
            id: app_id_from_path(&path),
            name: short,
            desc: path.clone(),
            path,
            mark,
            color,
            custom: false,
        });
        if out.len() >= 40 {
            break;
        }
    }
    out
}

/* ------------------------------------------------------------- association */

#[link(name = "shell32")]
extern "system" {
    fn SHChangeNotify(
        event: i32,
        flags: u32,
        item1: *const std::ffi::c_void,
        item2: *const std::ffi::c_void,
    );
}

/// 直接问系统「.pdf 现在到底由谁打开」，比自己拼注册表判断可靠。
/// kind: 1=COMMAND, 2=EXECUTABLE, 3=FRIENDLYDOCNAME, 15=DEFAULTICON, 20=PROGID
fn assoc_query_string(kind: i32, assoc: &str) -> Option<String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_NONE, ASSOCSTR};

    let wide: Vec<u16> = assoc.encode_utf16().chain(std::iter::once(0)).collect();
    let mut buf = vec![0u16; 2048];
    let mut len: u32 = buf.len() as u32;
    // 注意这个 API 有 6 个参数：pszAssoc(".pdf") 和 pszExtra(NULL) 是两个独立参数。
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR(kind),
            PCWSTR(wide.as_ptr()),
            PCWSTR(std::ptr::null()),
            Some(PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
    };
    if hr.is_err() {
        return None;
    }
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn notify_assoc_changed() {
    unsafe {
        // SHCNE_ASSOCCHANGED | SHCNF_IDLIST
        SHChangeNotify(0x0800_0000, 0x0000, std::ptr::null(), std::ptr::null());
    }
}

/* ------------------------------------------------- UserChoice hash (Win10/11) */

fn sub_1(data: &[u8], md5: &[u8]) -> [u8; 8] {
    let dwords = data.len() >> 2;
    let length = (dwords + if dwords & 1 == 0 { 1 } else { 0 }) - 1;
    let mut ret = [0u8; 8];
    if length <= 1 || length & 1 == 1 {
        return ret;
    }
    let dd: Vec<u32> = (0..length)
        .map(|i| u32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap()))
        .collect();
    let dm: [u32; 4] = [
        u32::from_le_bytes(md5[0..4].try_into().unwrap()),
        u32::from_le_bytes(md5[4..8].try_into().unwrap()),
        u32::from_le_bytes(md5[8..12].try_into().unwrap()),
        u32::from_le_bytes(md5[12..16].try_into().unwrap()),
    ];

    let mut v5 = 0u32;
    let mut v6 = 0usize;
    let v18 = (length - 2) >> 1;
    let mut v7 = v18;
    v7 += 1;
    let mut v8 = v7;
    let v19 = v7;
    let mut result = 0u32;
    let v9 = (dm[1] | 1).wrapping_add(0x13DB_0000);
    let v10 = (dm[0] | 1).wrapping_add(0x69FB_0000);

    while v8 > 0 {
        let a = dd[v6].wrapping_add(result);
        v6 += 2;
        let t1 = v10
            .wrapping_mul(a)
            .wrapping_sub(0x10FA_9605u32.wrapping_mul(a >> 16));
        let v12 = 0x79F8_A395u32
            .wrapping_mul(t1)
            .wrapping_add(0x689B_6B9Fu32.wrapping_mul(t1 >> 16));
        let v13 = 0xEA97_0001u32
            .wrapping_mul(v12)
            .wrapping_sub(0x3C10_1569u32.wrapping_mul(v12 >> 16));
        let v14 = v13.wrapping_add(v5);
        let s = dd[v6 - 1].wrapping_add(v13);
        let v15 = v9
            .wrapping_mul(s)
            .wrapping_sub(0x3CE8_EC25u32.wrapping_mul(s >> 16));
        let t2 = 0x59C3_AF2Du32
            .wrapping_mul(v15)
            .wrapping_sub(0x2232_E0F1u32.wrapping_mul(v15 >> 16));
        result = 0x1EC9_0001u32
            .wrapping_mul(t2)
            .wrapping_add(0x35BD_1EC9u32.wrapping_mul(t2 >> 16));
        v5 = result.wrapping_add(v14);
        v8 -= 1;
    }

    if length - 2 - 2 * v18 == 1 {
        let s = dd[2 * v19 as usize].wrapping_add(result);
        let v16 = s
            .wrapping_mul(v10)
            .wrapping_sub(0x10FA_9605u32.wrapping_mul(s >> 16));
        let u = 0x689B_6B9Fu32
            .wrapping_mul(v16 >> 16)
            .wrapping_add(0x79F8_A395u32.wrapping_mul(v16));
        let v17 = 0x3964_6B9Fu32
            .wrapping_mul(v16 >> 16)
            .wrapping_add(0x28DB_A395u32.wrapping_mul(v16))
            .wrapping_sub(0x3C10_1569u32.wrapping_mul(u >> 16));
        let t3 = v17
            .wrapping_mul(v9)
            .wrapping_sub(0x3CE8_EC25u32.wrapping_mul(v17 >> 16));
        let t4 = 0x59C3_AF2Du32
            .wrapping_mul(t3)
            .wrapping_sub(0x2232_E0F1u32.wrapping_mul(t3 >> 16));
        result = 0x35BD_1EC9u32
            .wrapping_mul(t4 >> 16)
            .wrapping_add(0x2A18_AF2Du32.wrapping_mul(t3))
            .wrapping_sub(0xFD6B_E0F1u32.wrapping_mul(t3 >> 16));
        v5 = v5.wrapping_add(result).wrapping_add(v17);
    }

    ret[0..4].copy_from_slice(&result.to_le_bytes());
    ret[4..8].copy_from_slice(&v5.to_le_bytes());
    ret
}

fn sub_2(data: &[u8], md5: &[u8]) -> [u8; 8] {
    let dwords = data.len() >> 2;
    let length = (dwords + if dwords & 1 == 0 { 1 } else { 0 }) - 1;
    let mut ret = [0u8; 8];
    if length <= 1 || length & 1 == 1 {
        return ret;
    }
    let dd: Vec<u32> = (0..length)
        .map(|i| u32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap()))
        .collect();
    let dm: [u32; 4] = [
        u32::from_le_bytes(md5[0..4].try_into().unwrap()),
        u32::from_le_bytes(md5[4..8].try_into().unwrap()),
        u32::from_le_bytes(md5[8..12].try_into().unwrap()),
        u32::from_le_bytes(md5[12..16].try_into().unwrap()),
    ];

    let mut v5 = 0u32;
    let mut v6 = 0usize;
    let mut v7 = 0u32;
    let v25 = (length - 2) >> 1;
    let v21 = dm[0] | 1;
    let v22 = dm[1] | 1;
    let v23 = 0xB111_0000u32.wrapping_mul(v21);
    let v24 = 0x16F5_0000u32.wrapping_mul(v22);
    let mut v8 = v25 + 1;

    while v8 > 0 {
        v6 += 2;
        let x = dd[v6 - 2].wrapping_add(v5);
        let v9 = v23
            .wrapping_mul(x)
            .wrapping_sub(0x3067_4EEFu32.wrapping_mul(v21.wrapping_mul(x) >> 16));
        let v10 = v9 >> 16;
        let t = 0x5B9F_0000u32
            .wrapping_mul(v9)
            .wrapping_sub(0x78F7_A461u32.wrapping_mul(v10));
        let v11 = 0xE9B3_0000u32
            .wrapping_mul(v10)
            .wrapping_add(0x12CE_B96Du32.wrapping_mul(t >> 16));
        let v12 = 0x1D83_0000u32
            .wrapping_mul(v11)
            .wrapping_add(0x257E_1D83u32.wrapping_mul(v11 >> 16));
        let y = v12.wrapping_add(dd[v6 - 1]);
        let z = v24
            .wrapping_mul(y)
            .wrapping_sub(0x5D8B_E90Bu32.wrapping_mul(v22.wrapping_mul(y) >> 16));
        let v13 = z >> 16;
        let v14 = (0x96FF_0000u32
            .wrapping_mul(z)
            .wrapping_sub(0x2C7C_6901u32.wrapping_mul(v13)))
            >> 16;
        let u = 0x7C93_2B89u32
            .wrapping_mul(v14)
            .wrapping_sub(0x5C89_0000u32.wrapping_mul(v13));
        v5 = 0xF231_0000u32
            .wrapping_mul(v14)
            .wrapping_sub(0x405B_6097u32.wrapping_mul(u >> 16));
        v7 = v7.wrapping_add(v5).wrapping_add(v12);
        v8 -= 1;
    }

    if length - 2 - 2 * v25 == 1 {
        let x = dd[2 * (v25 + 1) as usize].wrapping_add(v5);
        let v15 = v23
            .wrapping_mul(x)
            .wrapping_sub(0x3067_4EEFu32.wrapping_mul(v21.wrapping_mul(x) >> 16));
        let v16 = v15 >> 16;
        let v17 = (0x5B9F_0000u32
            .wrapping_mul(v15)
            .wrapping_sub(0x78F7_A461u32.wrapping_mul(v16)))
            >> 16;
        let p = 0xE9B3_0000u32
            .wrapping_mul(v16)
            .wrapping_add(0x12CE_B96Du32.wrapping_mul(v17));
        let v18 = 0x257E_1D83u32
            .wrapping_mul(p >> 16)
            .wrapping_add(0x3BC7_0000u32.wrapping_mul(v17));
        let z = v24
            .wrapping_mul(v18)
            .wrapping_sub(0x5D8B_E90Bu32.wrapping_mul(v18.wrapping_mul(v22) >> 16));
        let v19 = z >> 16;
        let v20 = (0x96FF_0000u32
            .wrapping_mul(z)
            .wrapping_sub(0x2C7C_6901u32.wrapping_mul(v19)))
            >> 16;
        let u = 0x7C93_2B89u32
            .wrapping_mul(v20)
            .wrapping_sub(0x5C89_0000u32.wrapping_mul(v19));
        v5 = 0xF231_0000u32
            .wrapping_mul(v20)
            .wrapping_sub(0x405B_6097u32.wrapping_mul(u >> 16));
        v7 = v7.wrapping_add(v5).wrapping_add(v18);
    }

    ret[0..4].copy_from_slice(&v5.to_le_bytes());
    ret[4..8].copy_from_slice(&v7.to_le_bytes());
    ret
}

fn user_choice_hash(ext: &str, sid: &str, prog: &str, filetime: u64) -> String {
    let exp = "user choice set via windows user experience {d18b6dd5-6124-4341-9318-804003bafa0b}";
    let raw = format!("{ext}{sid}{prog}{filetime:016x}{exp}\0").to_lowercase();
    let bytes: Vec<u8> = raw.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let digest = md5::Md5::digest(&bytes);
    let a = sub_1(&bytes, &digest);
    let b = sub_2(&bytes, &digest);
    let xored: Vec<u8> = a.iter().zip(b.iter()).map(|(x, y)| x ^ y).collect();
    base64::engine::general_purpose::STANDARD.encode(xored)
}

fn current_sid() -> Option<String> {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
        if len == 0 {
            windows_sys::Win32::Foundation::CloseHandle(token);
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr() as *mut std::ffi::c_void,
            len,
            &mut len,
        );
        windows_sys::Win32::Foundation::CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut wide: windows_sys::core::PWSTR = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut wide) == 0 {
            return None;
        }
        let mut n = 0usize;
        while *wide.add(n) != 0 {
            n += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(wide, n));
        LocalFree(wide as *mut std::ffi::c_void);
        Some(sid)
    }
}

fn find_progid_icon(prog: &str) -> Option<String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let cu = format!(r"Software\Classes\{}\DefaultIcon", prog);
    if let Ok(k) = hkcu.open_subkey(&cu) {
        let v: String = k.get_value("").ok()?;
        if !v.trim().is_empty() {
            return Some(v);
        }
    }
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    for base in [r"SOFTWARE\Classes\", r"SOFTWARE\WOW6432Node\Classes\"] {
        let path = format!("{}{}\\DefaultIcon", base, prog);
        if let Ok(k) = hklm.open_subkey(&path) {
            let v: String = k.get_value("").ok()?;
            if !v.trim().is_empty() {
                return Some(v);
            }
        }
    }
    None
}

fn is_our_prog(s: &str) -> bool {
    s.eq_ignore_ascii_case(PROG_ID) || s.to_lowercase().starts_with("pdfopener")
}

/// 读原 ProgID 在注册表里显示的文件类型名（默认值优先，其次 FriendlyName）。
fn find_progid_display(prog: &str) -> Option<String> {
    for (hive, base) in [
        (HKEY_CURRENT_USER, r"Software\Classes\"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Classes\"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Classes\"),
    ] {
        let path = format!("{}{}", base, prog);
        if let Ok(k) = RegKey::predef(hive).open_subkey(&path) {
            for value in ["", "FriendlyName"] {
                if let Ok(s) = k.get_value::<String, _>(value) {
                    let s = s.trim().to_string();
                    if !s.is_empty() && !s.contains("PDF便捷打开工具") {
                        return Some(s);
                    }
                }
            }
        }
    }
    None
}

/// 找出安装之前的 PDF 关联 ProgID。
/// 接管后 UserChoice 会指向本程序，所以还要回退到 .pdf 的 OpenWithProgids 列表，
/// 否则第二次运行就找不到原来的 WPS / Office，图标和类型名都会丢。
fn resolve_original_prog(cfg: &Config) -> Option<String> {
    let mut candidates: Vec<String> = Vec::new();
    let mut push = |s: String| {
        let s = s.trim().to_string();
        if !s.is_empty() && !is_our_prog(&s) && !candidates.contains(&s) {
            candidates.push(s);
        }
    };

    if let Some(p) = &cfg.original_prog_id {
        push(p.clone());
    }
    if let Some(p) = &cfg.previous_default {
        push(p.clone());
    }
    if let Some(uc) = &cfg.previous_user_choice {
        push(uc.prog_id.clone());
    }
    if let Ok(uc) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(USER_CHOICE) {
        if let Ok(p) = uc.get_value::<String, _>("ProgId") {
            push(p);
        }
    }
    for (hive, base) in [
        (HKEY_CURRENT_USER, r"Software\Classes\"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Classes\"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Classes\"),
    ] {
        let root = RegKey::predef(hive);
        let pdf = format!("{}.pdf", base);
        if let Ok(k) = root.open_subkey(&pdf) {
            if let Ok(p) = k.get_value::<String, _>("") {
                push(p);
            }
        }
        let ow = format!("{}.pdf\\OpenWithProgids", base);
        if let Ok(k) = root.open_subkey(&ow) {
            for (name, _) in k.enum_values().flatten() {
                push(name);
            }
        }
    }
    // 常见兜底，覆盖部分把 ProgID 写在别处的安装。
    for p in ["KWPS.PDF.9", "AcroExch.Document.DC", "MSEdgePDF", "ChromePDF"] {
        push(p.to_string());
    }

    candidates
        .into_iter()
        .find(|p| find_progid_icon(p).is_some() || find_progid_display(p).is_some())
}

#[link(name = "kernel32")]
extern "system" {
    fn LocalFree(hmem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
}

// Windows 11 的 UserChoice 键上有一条针对当前用户的 Deny SetValue ACE，
// 直接写会被拒绝；这里把 DACL 替换为当前用户完全控制。
fn grant_userchoice_write() -> Result<(), String> {
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSidToSidW, SetEntriesInAclW, SetSecurityInfo, EXPLICIT_ACCESS_W,
        SE_REGISTRY_KEY, SET_ACCESS, TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
    };
    use windows_sys::Win32::Security::{ACL, DACL_SECURITY_INFORMATION, PSID};

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        // 只请求 READ_CONTROL | WRITE_DAC；请求 SET_VALUE 会被系统已有的 Deny ACE 拒绝。
        .open_subkey_with_flags(USER_CHOICE, 0x0006_0000)
        .map_err(|e| format!("无法打开 UserChoice：{e}"))?;
    let sid_text = current_sid().ok_or_else(|| "无法获取当前用户 SID".to_string())?;
    let sid_wide: Vec<u16> = sid_text.encode_utf16().chain([0]).collect();
    let mut sid: PSID = std::ptr::null_mut();
    if unsafe { ConvertStringSidToSidW(sid_wide.as_ptr(), &mut sid) } == 0 {
        return Err("无法解析用户 SID".into());
    }

    let entry = EXPLICIT_ACCESS_W {
        grfAccessPermissions: 0xF003F, // KEY_ALL_ACCESS
        grfAccessMode: SET_ACCESS,
        grfInheritance: 0,
        Trustee: TRUSTEE_W {
            pMultipleTrustee: std::ptr::null_mut(),
            MultipleTrusteeOperation: 0,
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_USER,
            ptstrName: sid as *mut u16,
        },
    };

    let mut acl: *mut ACL = std::ptr::null_mut();
    let rc = unsafe { SetEntriesInAclW(1, &entry, std::ptr::null(), &mut acl) };
    if rc != 0 {
        unsafe { LocalFree(sid as *mut std::ffi::c_void) };
        return Err(format!("构造 ACL 失败：{rc}"));
    }
    let rc = unsafe {
        SetSecurityInfo(
            key.raw_handle() as *mut std::ffi::c_void,
            SE_REGISTRY_KEY,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            acl,
            std::ptr::null(),
        )
    };
    unsafe {
        LocalFree(acl as *mut std::ffi::c_void);
        LocalFree(sid as *mut std::ffi::c_void);
    }
    if rc != 0 {
        return Err(format!("修改 UserChoice 权限失败：{rc}"));
    }
    Ok(())
}

fn write_user_choice_latest(prog: &str) -> Result<String, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let path = r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.pdf\UserChoiceLatest";
    let key = hkcu
        .open_subkey_with_flags(path, 0x0002 | 0x0001 | 0x0004)
        .map_err(|e| format!("无法打开 UserChoiceLatest：{e}"))?;
    let info = key.query_info().map_err(|e| e.to_string())?;
    let ft = ((info.last_write_time.dwHighDateTime as u64) << 32)
        | info.last_write_time.dwLowDateTime as u64;
    let ft = ft - (ft % 600_000_000);
    let sid = current_sid().ok_or_else(|| "无法获取当前用户 SID".to_string())?;
    let hash = user_choice_hash(".pdf", &sid, prog, ft);
    key.set_value("Hash", &hash).map_err(|e| e.to_string())?;
    key.set_value("ProgId", &prog.to_string())
        .map_err(|e| e.to_string())?;
    let (sub, _) = key.create_subkey("ProgId").map_err(|e| e.to_string())?;
    sub.set_value("ProgId", &prog.to_string())
        .map_err(|e| e.to_string())?;
    Ok(hash)
}

fn force_write_user_choice(prog: &str) -> Result<String, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey(USER_CHOICE);
    let (key, _) = hkcu
        .create_subkey(USER_CHOICE)
        .map_err(|e| format!("无法创建 UserChoice：{e}"))?;
    let info = key.query_info().map_err(|e| e.to_string())?;
    let ft = ((info.last_write_time.dwHighDateTime as u64) << 32)
        | info.last_write_time.dwLowDateTime as u64;
    let ft = ft - (ft % 600_000_000);
    let sid = current_sid().ok_or_else(|| "无法获取当前用户 SID".to_string())?;
    let hash = user_choice_hash(".pdf", &sid, prog, ft);
    key.set_value("ProgId", &prog.to_string())
        .map_err(|e| e.to_string())?;
    key.set_value("Hash", &hash).map_err(|e| e.to_string())?;
    Ok(hash)
}

fn write_user_choice(prog: &str) -> Result<String, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _key = match hkcu.open_subkey(USER_CHOICE) {
        Ok(k) => k,
        Err(_) => hkcu
            .create_subkey(USER_CHOICE)
            .map_err(|e| format!("无法创建 UserChoice：{e}"))?
            .0,
    };
    grant_userchoice_write()?;
    let key = hkcu
        .open_subkey(USER_CHOICE)
        .map_err(|e| e.to_string())?;
    let info = key.query_info().map_err(|e| e.to_string())?;
    let ft = ((info.last_write_time.dwHighDateTime as u64) << 32)
        | info.last_write_time.dwLowDateTime as u64;
    let ft = ft - (ft % 600_000_000);
    let sid = current_sid().ok_or_else(|| "无法获取当前用户 SID".to_string())?;
    let hash = user_choice_hash(".pdf", &sid, prog, ft);
    key.set_value("ProgId", &prog.to_string())
        .map_err(|e| e.to_string())?;
    key.set_value("Hash", &hash).map_err(|e| e.to_string())?;
    Ok(hash)
}

fn is_our_prog_id(s: &str) -> bool {
    if is_our_prog(s) {
        return true;
    }
    // 「打开方式 → 始终使用此应用」时，Windows 常写成 Applications\pdf-opener.exe。
    let s = s.to_lowercase();
    s.contains("pdf-opener") || s.contains("pdfopener")
}

fn is_our_exe_command(s: &str) -> bool {
    let s = s.to_lowercase();
    s.contains("pdf-opener.exe") || s.contains("pdfopener.exe")
}

/// 系统实际打开 .pdf 的命令是否指向本程序。
/// 只看 UserChoice.ProgId 是否等于 PdfOpener.PDF 会漏掉很多情况：
/// 用户手动选「始终使用此应用」、HKLM 级默认值、Applications\exe 形式的 ProgID 等。
fn is_default() -> bool {
    for kind in [2i32, 1i32] {
        // EXECUTABLE / COMMAND
        if let Some(v) = assoc_query_string(kind, ".pdf") {
            if is_our_exe_command(&v) {
                return true;
            }
        }
    }
    if let Some(p) = assoc_query_string(20, ".pdf") {
        if is_our_prog_id(&p) {
            return true;
        }
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(uc) = hkcu.open_subkey(USER_CHOICE) {
        let prog: String = uc.get_value("ProgId").unwrap_or_default();
        if is_our_prog_id(&prog) {
            return true;
        }
    }
    for (hive, key) in [
        (HKEY_CURRENT_USER, r"Software\Classes\.pdf"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Classes\.pdf"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Classes\.pdf"),
    ] {
        if let Ok(k) = RegKey::predef(hive).open_subkey(key) {
            if let Ok(v) = k.get_value::<String, _>("") {
                if is_our_prog_id(&v) {
                    return true;
                }
            }
        }
    }
    false
}

fn current_prog_id() -> String {
    if let Some(p) = assoc_query_string(20, ".pdf") {
        return p;
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(uc) = hkcu.open_subkey(USER_CHOICE) {
        if let Ok(p) = uc.get_value::<String, _>("ProgId") {
            if !p.is_empty() {
                return p;
            }
        }
    }
    for (hive, key) in [
        (HKEY_CURRENT_USER, r"Software\Classes\.pdf"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Classes\.pdf"),
    ] {
        if let Ok(k) = RegKey::predef(hive).open_subkey(key) {
            if let Ok(v) = k.get_value::<String, _>("") {
                if !v.is_empty() {
                    return v;
                }
            }
        }
    }
    String::new()
}

/* ------------------------------------------------- official default-assoc API */

fn register_app_capabilities() -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (reg, _) = hkcu
        .create_subkey(r"Software\RegisteredApplications")
        .map_err(|e| e.to_string())?;
    reg.set_value("PdfOpener", &r"Software\PdfOpener\Capabilities")
        .map_err(|e| e.to_string())?;

    let (cap, _) = hkcu
        .create_subkey(r"Software\PdfOpener\Capabilities")
        .map_err(|e| e.to_string())?;
    cap.set_value("ApplicationName", &"PDF便捷打开工具")
        .map_err(|e| e.to_string())?;
    cap.set_value("ApplicationDescription", &"点击 PDF 后选择程序，用完即退")
        .map_err(|e| e.to_string())?;
    let (fa, _) = hkcu
        .create_subkey(r"Software\PdfOpener\Capabilities\FileAssociations")
        .map_err(|e| e.to_string())?;
    fa.set_value(".pdf", &PROG_ID).map_err(|e| e.to_string())?;
    Ok(())
}

fn set_default_via_api(app_name: &str, ext: &str) -> Result<(), String> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        ApplicationAssociationRegistration, IApplicationAssociationRegistration, AT_FILEEXTENSION,
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let aar: IApplicationAssociationRegistration = CoCreateInstance(
            &ApplicationAssociationRegistration,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .map_err(|e| e.to_string())?;
        let app_w: Vec<u16> = format!("{app_name}\0").encode_utf16().collect();
        let ext_w: Vec<u16> = format!("{ext}\0").encode_utf16().collect();
        aar.SetAppAsDefault(
            windows::core::PCWSTR(app_w.as_ptr()),
            windows::core::PCWSTR(ext_w.as_ptr()),
            AT_FILEEXTENSION,
        )
        .map_err(|e| e.to_string())
    }
}

/* ---------------------------------------------------------------- commands */

#[tauri::command]
fn get_initial_pdf() -> Option<String> {
    env::args()
        .skip(1)
        .find(|a| a.to_lowercase().ends_with(".pdf"))
}

#[tauri::command]
fn get_status() -> Value {
    let cfg = load_config();
    let current_prog = current_prog_id();
    json!({
        "apps": detect_apps(&cfg),
        "isDefault": is_default(),
        "currentProgId": current_prog,
        "githubUrl": GITHUB_URL,
        "installedPath": install_dir().join(EXE_NAME).to_string_lossy(),
        "previousDefault": cfg.previous_default,
        "previousUserChoice": cfg.previous_user_choice,
        "configPath": config_path().to_string_lossy(),
    })
}

#[tauri::command]
fn get_picker_data() -> Value {
    let cfg = load_config();
    let installed: Vec<PickerApp> = detected_apps_raw(&cfg)
        .into_iter()
        .map(|a| {
            let enabled = !cfg.disabled_apps.contains(&a.id);
            PickerApp { app: a, enabled }
        })
        .collect();
    json!({
        "installed": installed,
        "system": system_pdf_candidates(&cfg),
    })
}

#[tauri::command]
fn set_app_enabled(id: String, enabled: bool) -> Result<Value, String> {
    let mut cfg = load_config();
    cfg.disabled_apps.retain(|x| x != &id);
    if !enabled {
        cfg.disabled_apps.push(id);
    }
    save_config(&cfg)?;
    Ok(json!({ "ok": true, "apps": detect_apps(&cfg) }))
}

#[tauri::command]
fn reorder_apps(order: Vec<String>) -> Result<Value, String> {
    let mut cfg = load_config();
    cfg.app_order = order;
    save_config(&cfg)?;
    Ok(json!({ "ok": true, "apps": detect_apps(&cfg) }))
}

#[tauri::command]
fn open_with_path(path: String, pdf: String, app: AppHandle) -> Result<(), String> {
    if !Path::new(&path).is_file() {
        return Err(format!("程序文件不存在：{}", path));
    }
    if !Path::new(&pdf).is_file() {
        return Err(format!("PDF 文件不存在：{}", pdf));
    }
    Command::new(&path)
        .arg(&pdf)
        .spawn()
        .map_err(|e| format!("启动失败：{e}"))?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn open_with(id: String, pdf: String, app: AppHandle) -> Result<(), String> {
    let cfg = load_config();
    let entry = detect_apps(&cfg)
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| "没有找到这个程序".to_string())?;

    if !Path::new(&entry.path).is_file() {
        return Err(format!("程序文件不存在：{}", entry.path));
    }
    if !Path::new(&pdf).is_file() {
        return Err(format!("PDF 文件不存在：{}", pdf));
    }

    Command::new(&entry.path)
        .arg(&pdf)
        .spawn()
        .map_err(|e| format!("启动失败：{e}"))?;

    // 任务完成，立刻退出，不留后台进程。
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn open_with_system(pdf: String, app: AppHandle) -> Result<(), String> {
    Command::new("rundll32.exe")
        .args(["shell32.dll,OpenAs_RunDLL", &pdf])
        .spawn()
        .map_err(|e| format!("打开系统对话框失败：{e}"))?;
    app.exit(0);
    Ok(())
}

fn install_association_impl(use_current_exe: bool) -> Result<Value, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let mut cfg = load_config();

    let current = env::current_exe().map_err(|e| e.to_string())?;
    // 安装器安装时直接注册 $INSTDIR 里的 exe；便携/设置页使用时复制到 LocalAppData。
    // 判断是否已由安装器部署：同目录下存在 uninstall.exe，则直接用当前路径，避免再复制一份。
    let deployed = current
        .parent()
        .map(|d| d.join("uninstall.exe").exists())
        .unwrap_or(false);
    let target = if use_current_exe || deployed {
        current
    } else {
        let t = install_dir().join(EXE_NAME);
        fs::create_dir_all(install_dir()).map_err(|e| e.to_string())?;
        if current != t {
            if t.exists() {
                let _ = fs::remove_file(&t);
            }
            fs::copy(&current, &t).map_err(|e| format!("复制程序失败：{e}"))?;
        }
        t
    };

    // 原关联的 ProgID、类型名与图标：全部持久化，后续每次接管都沿用，
    // 即便 UserChoice 已经指向本程序也不会退化成本程序的图标/类型名。
    let old_prog = resolve_original_prog(&cfg);
    if cfg.original_prog_id.is_none() {
        cfg.original_prog_id = old_prog.clone();
    }
    if cfg.original_type_name.is_none() {
        cfg.original_type_name = old_prog.as_deref().and_then(find_progid_display);
    }
    if cfg.original_icon.is_none() {
        cfg.original_icon = old_prog.as_deref().and_then(find_progid_icon);
    }

    // 备份原关联，便于一键恢复。
    if cfg.previous_default.is_none() {
        if let Some(p) = &old_prog {
            cfg.previous_default = Some(p.clone());
        }
    }
    if cfg.previous_user_choice.is_none() {
        if let Ok(uc) = hkcu.open_subkey(USER_CHOICE) {
            let prog: String = uc.get_value("ProgId").unwrap_or_default();
            let hash: String = uc.get_value("Hash").unwrap_or_default();
            if !prog.is_empty() {
                cfg.previous_user_choice = Some(UserChoiceBackup {
                    prog_id: prog,
                    hash,
                });
            }
        }
    }

    // 注册 ProgID。
    let (prog, _) = hkcu
        .create_subkey(r"Software\Classes\PdfOpener.PDF")
        .map_err(|e| e.to_string())?;
    // 资源管理器「类型」列读的是 ProgID 的显示名，沿用安装前的值
    // （例如「WPS PDF 文档」），不写本程序的产品名。
    let display_name = cfg
        .original_type_name
        .clone()
        .unwrap_or_else(|| "PDF 文档".to_string());
    prog.set_value("", &display_name).map_err(|e| e.to_string())?;
    prog.set_value("FriendlyName", &display_name)
        .map_err(|e| e.to_string())?;

    let (cmd, _) = hkcu
        .create_subkey(r"Software\Classes\PdfOpener.PDF\shell\open\command")
        .map_err(|e| e.to_string())?;
    let cmd_line = format!("\"{}\" \"%1\"", target.to_string_lossy());
    cmd.set_value("", &cmd_line).map_err(|e| e.to_string())?;

    // 沿用原程序的 PDF 图标，不改文件外观。
    let icon_path = r"Software\Classes\PdfOpener.PDF\DefaultIcon";
    let _ = hkcu.delete_subkey(icon_path);
    if let Some(icon) = &cfg.original_icon {
        let (icon_key, _) = hkcu.create_subkey(icon_path).map_err(|e| e.to_string())?;
        icon_key.set_value("", icon).map_err(|e| e.to_string())?;
    }

    // 只注册为“打开方式”候选，绝不改系统默认关联和图标；
    // 默认程序由用户在 Windows 设置里自己选。
    register_app_capabilities()?;

    let (open_with, _) = hkcu
        .create_subkey(r"Software\Classes\.pdf\OpenWithProgids")
        .map_err(|e| e.to_string())?;
    open_with
        .set_value(PROG_ID, &"")
        .map_err(|e| e.to_string())?;

    save_config(&cfg)?;
    notify_assoc_changed();

    Ok(json!({
        "ok": true,
        "target": target.to_string_lossy(),
        "isDefault": is_default(),
    }))
}

#[tauri::command]
fn install_association() -> Result<Value, String> {
    install_association_impl(false)
}

#[tauri::command]
fn restore_association() -> Result<Value, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let mut cfg = load_config();

    if let Ok(cls) = hkcu.open_subkey(PDF_CLASS) {
        if let Some(old) = &cfg.previous_default {
            cls.set_value("", old).map_err(|e| e.to_string())?;
        } else {
            let _ = cls.delete_value("");
        }
        if let Ok(open_with) = cls.open_subkey("OpenWithProgids") {
            let _ = open_with.delete_value(PROG_ID);
        }
    }

    let _ = hkcu.delete_subkey_all(r"Software\Classes\PdfOpener.PDF");

    let restore_prog = cfg
        .previous_user_choice
        .as_ref()
        .map(|u| u.prog_id.clone())
        .or_else(|| cfg.previous_default.clone());
    if let Some(prog) = restore_prog {
        // 重新按当前键时间算哈希，避免恢复后关联失效。
        write_user_choice(&prog)?;
    } else {
        let _ = hkcu.delete_subkey(USER_CHOICE);
    }

    cfg.previous_default = None;
    cfg.previous_user_choice = None;
    save_config(&cfg)?;
    notify_assoc_changed();

    Ok(json!({ "ok": true, "isDefault": is_default() }))
}

fn uninstall_app_impl() -> Result<Value, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let cfg = load_config();

    // 删除 ProgID / 能力注册 / 自定义程序配置
    let _ = hkcu.delete_subkey_all(r"Software\Classes\PdfOpener.PDF");
    let _ = hkcu.delete_subkey_all(r"Software\PdfOpener");
    if let Ok(reg) = hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", 0x0002) {
        let _ = reg.delete_value("PdfOpener");
    }

    // 恢复 .pdf 的 Classes 默认值
    if let Ok(cls) = hkcu.open_subkey_with_flags(PDF_CLASS, 0x0006) {
        if let Some(old) = &cfg.previous_default {
            let _ = cls.set_value("", old);
        } else {
            let _ = cls.delete_value("");
        }
        if let Ok(ow) = cls.open_subkey_with_flags("OpenWithProgids", 0x0002) {
            let _ = ow.delete_value(PROG_ID);
        }
    }

    // 只处理“指向我们”的 UserChoice；如果用户已经改回别的程序就不要动。
    let current = hkcu
        .open_subkey(USER_CHOICE)
        .ok()
        .and_then(|k| k.get_value::<String, _>("ProgId").ok())
        .unwrap_or_default();
    if current == PROG_ID {
        let restored = cfg
            .previous_user_choice
            .as_ref()
            .map(|u| u.prog_id.clone())
            .or_else(|| cfg.previous_default.clone());
        let mut ok = false;
        if let Some(prog) = restored {
            ok = write_user_choice(&prog).is_ok();
        }
        if !ok {
            let _ = hkcu.delete_subkey(USER_CHOICE);
        }
    }

    // 清理配置；如果从安装目录运行，exe 由 NSIS 卸载器删除。
    let _ = fs::remove_file(config_path());
    let _ = fs::remove_dir(config_path().parent().unwrap_or(Path::new("")));
    let installed = install_dir().join(EXE_NAME);
    if env::current_exe().map(|p| p != installed).unwrap_or(true) {
        let _ = fs::remove_file(&installed);
        let _ = fs::remove_dir(install_dir());
    }

    notify_assoc_changed();
    Ok(json!({ "ok": true }))
}

#[tauri::command]
fn uninstall_app() -> Result<Value, String> {
    uninstall_app_impl()
}

#[tauri::command]
fn install_and_default() -> Result<Value, String> {
    install_and_default_impl()
}

fn install_and_default_impl() -> Result<Value, String> {
    install_association_impl(true)?;
    let _ = set_default_via_api("PdfOpener", ".pdf");
    if !is_default() {
        // Windows 11 拦截自动切换时，直接打开“默认应用”页面让用户点一次。
        let _ = open_default_settings_impl();
    }
    Ok(json!({ "ok": true, "isDefault": is_default() }))
}

fn open_association_ui_impl() -> Result<(), String> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        ApplicationAssociationRegistrationUI, IApplicationAssociationRegistrationUI,
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let ui: IApplicationAssociationRegistrationUI = CoCreateInstance(
            &ApplicationAssociationRegistrationUI,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .map_err(|e| e.to_string())?;
        let app: Vec<u16> = "PdfOpener\0".encode_utf16().collect();
        ui.LaunchAdvancedAssociationUI(windows::core::PCWSTR(app.as_ptr()))
            .map_err(|e| e.to_string())
    }
}

fn open_default_settings_impl() -> Result<(), String> {
    Command::new("explorer.exe")
        .arg("ms-settings:defaultapps")
        .spawn()
        .map_err(|e| format!("打开设置失败：{e}"))?;
    Ok(())
}

#[tauri::command]
fn open_default_settings() -> Result<(), String> {
    open_default_settings_impl()
}

#[tauri::command]
fn open_github() -> Result<(), String> {
    Command::new("explorer.exe")
        .arg(GITHUB_URL)
        .spawn()
        .map_err(|e| format!("打开 GitHub 失败：{e}"))?;
    Ok(())
}

#[tauri::command]
fn pick_exe() -> Option<String> {
    rfd::FileDialog::new()
        .add_filter("可执行程序", &["exe"])
        .pick_file()
        .map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
fn add_custom_app(name: String, path: String) -> Result<Value, String> {
    let p = PathBuf::from(&path);
    if !p.is_file() {
        return Err("选择的文件不存在".into());
    }
    let id = app_id_from_path(&path);

    let mut cfg = load_config();
    cfg.custom_apps.retain(|a| a.id != id);
    cfg.custom_apps.push(AppEntry {
        id,
        name: name.trim().to_string(),
        desc: p.to_string_lossy().into_owned(),
        path: path.clone(),
        mark: name.chars().next().unwrap_or('?').to_string(),
        color: "#6b7280".into(),
        custom: true,
    });
    save_config(&cfg)?;
    Ok(json!({ "ok": true, "apps": detect_apps(&cfg) }))
}

#[tauri::command]
fn remove_custom_app(id: String) -> Result<Value, String> {
    let mut cfg = load_config();
    cfg.custom_apps.retain(|a| a.id != id);
    save_config(&cfg)?;
    Ok(json!({ "ok": true, "apps": detect_apps(&cfg) }))
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_choice_hash_matches_known_sample() {
        // 已知样例：来自 SetUserFTA / tools_setfta 的实测数据
        let h = user_choice_hash(
            ".3g2",
            "S-1-5-21-819709642-920330688-1657285119-500",
            "WMP11.AssocFile.3G2",
            0x01d4_d982_6724_6000,
        );
        assert_eq!(h, "PCCqEmkvW2Y=");
    }

    #[test]
    fn default_detection_accepts_windows_open_with_progids() {
        // 用户在 Windows「打开方式 → 始终使用此应用」里选 exe 时，
        // UserChoice.ProgId 常写成 Applications\pdf-opener.exe，而不是我们的 ProgID。
        assert!(is_our_prog_id("PdfOpener.PDF"));
        assert!(is_our_prog_id(r"Applications\pdf-opener.exe"));
        assert!(is_our_prog_id("Applications\\PdfOpener.exe"));
        assert!(!is_our_prog_id("KWPS.PDF.9"));
        assert!(!is_our_prog_id("MSEdgePDF"));

        assert!(is_our_exe_command(
            r#""C:\Users\Me\AppData\Local\Programs\PDF便捷打开工具\pdf-opener.exe" "%1""#
        ));
        assert!(is_our_exe_command(r"C:\Tools\PdfOpener.exe"));
        assert!(!is_our_exe_command(
            r#""D:\金山WPS\WPS Office\office6\wps.exe" /pdf "%1""#
        ));
    }
}

fn main() {
    // 静默安装/恢复：便于部署脚本或命令行一键接管，执行完立刻退出。
    let args: Vec<String> = env::args().collect();
    // 在别的电脑上排查「明明接管了却显示没接管」时，可直接看系统实际关联。
    if args.iter().any(|a| a == "--status") {
        println!("{}", get_status());
        return;
    }
    if args.iter().any(|a| a == "--debug-assoc") {
        for (kind, name) in [
            (1, "COMMAND"),
            (2, "EXECUTABLE"),
            (3, "FRIENDLYDOCNAME"),
            (15, "DEFAULTICON"),
            (20, "PROGID"),
        ] {
            println!("{} = {:?}", name, assoc_query_string(kind, ".pdf"));
        }
        println!("isDefault = {}", is_default());
        return;
    }
    if args.iter().any(|a| a == "--install-and-default") {
        match install_and_default_impl() {
            Ok(v) => println!("{}", v),
            Err(e) => eprintln!("{}", e),
        }
        return;
    }
    if args.iter().any(|a| a == "--install-association") {
        match install_association_impl(false) {
            Ok(v) => println!("{}", v),
            Err(e) => eprintln!("{}", e),
        }
        return;
    }
    if args.iter().any(|a| a == "--restore-association") {
        match restore_association() {
            Ok(v) => println!("{}", v),
            Err(e) => eprintln!("{}", e),
        }
        return;
    }
    if args.iter().any(|a| a == "--uninstall") {
        match uninstall_app_impl() {
            Ok(v) => println!("{}", v),
            Err(e) => eprintln!("{}", e),
        }
        return;
    }
    if args.iter().any(|a| a == "--open-assoc-ui") {
        match open_association_ui_impl() {
            Ok(()) => println!("{{\"ok\":true}}"),
            Err(e) => eprintln!("{}", e),
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--write-latest") {
        let prog = args.get(pos + 1).cloned().unwrap_or_default();
        match write_user_choice_latest(&prog) {
            Ok(h) => println!("{{\"ok\":true,\"hash\":\"{h}\"}}"),
            Err(e) => eprintln!("{}", e),
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--force-user-choice") {
        let prog = args.get(pos + 1).cloned().unwrap_or_default();
        match force_write_user_choice(&prog) {
            Ok(h) => println!("{{\"ok\":true,\"hash\":\"{h}\"}}"),
            Err(e) => eprintln!("{}", e),
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--set-default") {
        let app = args.get(pos + 1).cloned().unwrap_or_default();
        let ext = args.get(pos + 2).cloned().unwrap_or_else(|| ".pdf".into());
        match set_default_via_api(&app, &ext) {
            Ok(()) => println!("{{\"ok\":true}}"),
            Err(e) => eprintln!("{}", e),
        }
        return;
    }

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_initial_pdf,
            get_status,
            get_picker_data,
            set_app_enabled,
            reorder_apps,
            open_with,
            open_with_path,
            open_with_system,
            install_association,
            install_and_default,
            restore_association,
            uninstall_app,
            open_default_settings,
            open_github,
            pick_exe,
            add_custom_app,
            remove_custom_app,
            quit,
        ])
        .run(tauri::generate_context!())
        .expect("PDF便捷打开工具启动失败");
}
