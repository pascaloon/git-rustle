//! Small embedded monochrome SVGs; GPUI caches their rasterization.
use gpui::{AssetSource, SharedString, Styled, px, rgb, svg};
use std::borrow::Cow;
pub struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == "rustle/app-icon.png" {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../assets/app-icon.png"
            ))));
        }
        let name = match path {
            "icons/circle-x.svg" => "clear",
            "icons/check.svg" => "check",
            "icons/chevron-down.svg" => "down",
            "icons/loader.svg" => "spinner",
            _ => path.strip_prefix("rustle/").unwrap_or(""),
        };
        // These three masks are stacked on Home. GPUI caches each stroke in
        // the SVG atlas and applies the palette at paint time.
        let lane = match name {
            "trunk" => Some(
                "<path d='M4 72h48m16 0h84m16 0h102m16 0h98'/><circle cx='60' cy='72' r='7'/><circle cx='160' cy='72' r='7'/><circle cx='278' cy='72' r='7'/>",
            ),
            "fork" => Some(
                "<path d='M67 70C93 70 88 26 126 26h57m14 0h17c36 0 30 44 57 44M197 26h187'/><circle cx='190' cy='26' r='6'/><circle cx='329' cy='26' r='5' fill='black'/>",
            ),
            "topic" => Some(
                "<path d='M167 74c27 0 21 44 60 44h18m14 0h76c36 0 29-46 62-46'/><circle cx='252' cy='118' r='6'/><circle cx='316' cy='118' r='5' fill='black'/>",
            ),
            _ => None,
        };
        if let Some(lane) = lane {
            return Ok(Some(Cow::Owned(format!("<svg xmlns='http://www.w3.org/2000/svg' width='384' height='144' viewBox='0 0 384 144' fill='none' stroke='black' stroke-width='3' stroke-linecap='round'>{lane}</svg>").into_bytes())));
        }
        let body = match name {
            "project-folder" => {
                "<path stroke='none' fill='black' opacity='.65' d='M2 6a2 2 0 0 1 2-2h6l2 2h8a2 2 0 0 1 2 2v2H2z'/><rect x='2' y='8' width='20' height='12' rx='2' fill='black' stroke='none'/>"
            }
            "command" => {
                "<rect x='1.5' y='5' width='21' height='14' rx='2.5'/><path d='M5 9h.1M8.5 9h.1M12 9h.1M15.5 9h.1M19 9h.1M5 12h.1M8.5 12h.1M12 12h.1M15.5 12h.1M19 12h.1M8 15.5h8'/>"
            }
            "minimize" => "<path d='M5 12h14'/>",
            "maximize" => "<rect x='5' y='5' width='14' height='14' rx='2'/>",
            "restore" => {
                "<rect x='4' y='8' width='12' height='12' rx='2'/><path d='M8 8V6q0-2 2-2h8q2 0 2 2v8q0 2-2 2h-2'/>"
            }
            "sidebar" => "<rect x='2.5' y='4' width='19' height='16' rx='2.5'/><path d='M9 4v16'/>",
            "moon" => "<path d='M21 14A9.4 9.4 0 0 1 10 3a9.3 9.3 0 1 0 11 11Z'/>",
            "sun" => {
                "<circle cx='12' cy='12' r='4'/><path d='M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.4 1.4m11.2 11.2L19 19M5 19l1.4-1.4M17.6 6.4 19 5'/>"
            }
            "github" => {
                "<path d='M9 21v-3c-3 1-4-1-5-2m11 5v-3c0-1-.2-2-1-2.5 4-.4 6-2 6-6a5 5 0 0 0-1.6-3.7 5 5 0 0 0-.1-3.3c-1.5 0-3 .8-4 1.5a12 12 0 0 0-5 0c-1-.7-2.5-1.5-4-1.5a5 5 0 0 0-.1 3.3A5 5 0 0 0 4 9.5c0 4 2 5.6 6 6-.8.5-1 1.5-1 2.5'/>"
            }
            "gitlab" => "<path d='m2 13 3-10 3 7h8l3-7 3 10-10 8zM2 13l6-3 4 11 4-11 6 3'/>",
            "calendar" => {
                "<rect x='3' y='5' width='18' height='16' rx='2'/><path d='M7 3v4m10-4v4M3 10h18'/>"
            }
            "user" => "<circle cx='12' cy='7' r='4'/><path d='M4 21v-1a8 6 0 0 1 16 0v1'/>",
            "file" => "<path d='M5 3h9l5 5v13H5zM14 3v5h5'/>",
            "file-code" => "<path d='M5 3h9l5 5v13H5zM14 3v5h5 m9 12-2 3 2 3m6-6 2 3-2 3'/>",
            "file-text" => "<path d='M5 3h9l5 5v13H5zM14 3v5h5 M8 12h8M8 16h6'/>",
            "file-plus" => "<path d='M5 3h9l5 5v13H5zM14 3v5h5 M9 15h6m-3-3v6'/>",
            "file-minus" => "<path d='M5 3h9l5 5v13H5zM14 3v5h5 M9 15h6'/>",
            "file-rename" => "<path d='M5 3h9l5 5v13H5zM14 3v5h5 M8 15h8m-3-3 3 3-3 3'/>",
            "info" => "<circle cx='12' cy='12' r='9'/><path d='M12 11v6m0-10h.01'/>",
            "image" => {
                "<rect x='3' y='3' width='18' height='18' rx='2'/><circle cx='8' cy='8' r='2'/><path d='m3 18 5-5 4 4 4-7 5 8'/>"
            }
            "plus" => "<path d='M12 4v16M4 12h16'/>",
            "more" => "<path d='M5 12h.01M12 12h.01M19 12h.01' stroke-width='3'/>",
            "arrow-up" => "<path d='M12 20V4m-7 7 7-7 7 7'/>",
            "arrow-down" => "<path d='M12 4v16m-7-7 7 7 7-7'/>",
            "check-all" => {
                "<path d='m3 6 2 2 3-4m3 2h10M3 12l2 2 3-4m3 2h10M3 18l2 2 3-4m3 2h10'/>"
            }
            "uncheck-all" => "<path d='M3 6h4m4 0h10M3 12h4m4 0h10M3 18h4m4 0h10'/>",
            "sparkles" => {
                "<path d='m12 3 2.4 6.6L21 12l-6.6 2.4L12 21l-2.4-6.6L3 12l6.6-2.4ZM20 2v4m-2-2h4M4 18v4m-2-2h4'/>"
            }
            "trash" => "<path d='M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7m4-7v7'/>",
            "external-link" => "<path d='M14 3h7v7m0-7L10 14M10 3H3v18h18v-7'/>",
            "pipeline-pending" => "<circle cx='12' cy='12' r='9'/><path d='M12 7v5l3 2'/>",
            "pipeline-running" => "<circle cx='12' cy='12' r='9'/><path d='m10 8 6 4-6 4z'/>",
            "pipeline-success" => "<circle cx='12' cy='12' r='9'/><path d='m7 12 3 3 7-7'/>",
            "pipeline-warning" => "<path d='M12 3 2 21h20zM12 9v5m0 3h.01'/>",
            "pipeline-failed" => "<circle cx='12' cy='12' r='9'/><path d='m8 8 8 8m0-8-8 8'/>",
            "stash" => "<path d='M3 5h18v4H3zM5 9v12h14V9M9 13h6'/>",
            "broom" => "<path d='m16 3-5 10m-5-1 9 4-3 6-10-5zm0 3-2 3m5-2-2 3'/>",
            "tool" => {
                "<rect x='3' y='3' width='18' height='18' rx='3'/><path d='m10 8-4 4 4 4m4-8 4 4-4 4'/>"
            }
            "shield-check" => {
                "<path d='M12 3 4 6v6c0 5 8 9 8 9s8-4 8-9V6z'/><path d='m8 12 3 3 5-6'/>"
            }
            "shield-alert" => {
                "<path d='M12 3 4 6v6c0 5 8 9 8 9s8-4 8-9V6z'/><path d='M12 8v5m0 3h.01'/>"
            }
            "pull" => "<path d='M12 3v12m-5-5 5 5 5-5M4 17v4h16v-4'/>",
            "push" => "<path d='M12 16V4m-5 5 5-5 5 5M4 17v4h16v-4'/>",
            "check" => "<path d='m5 12 4 4L19 6'/>",
            "history" => "<path d='M3 11a9 9 0 1 1 2 7M3 4v7h7M12 7v5l3 2'/>",
            "undo" => "<path d='m8 4-5 5 5 5M3 9h10a7 7 0 0 1 7 7v4'/>",
            "redo" => "<path d='m16 4 5 5-5 5m5-5H11a7 7 0 0 0-7 7v4'/>",
            "close" => "<path d='m6 6 12 12M18 6 6 18'/>",
            "down" => "<path d='m6 9 6 6 6-6'/>",
            "copy" => "<rect x='8' y='8' width='12' height='13' rx='2'/><path d='M16 8V3H3v13h5'/>",
            "clear" => "<circle cx='12' cy='12' r='9'/><path d='m9 9 6 6m0-6-6 6'/>",
            "search" => "<circle cx='10' cy='10' r='6'/><path d='m15 15 5 5'/>",
            "refresh" => "<path d='M20 8a8 8 0 1 0 0 8M20 3v5h-5'/>",
            "spinner" => "<path d='M12 3a9 9 0 1 1-9 9'/>",
            "settings" => {
                "<path d='M10.186 4.723L10.436 2.123L13.564 2.123L13.814 4.723L15.863 5.571L17.878 3.91L20.09 6.122L18.429 8.137L19.277 10.186L21.877 10.436L21.877 13.564L19.277 13.814L18.429 15.863L20.09 17.878L17.878 20.09L15.863 18.429L13.814 19.277L13.564 21.877L10.436 21.877L10.186 19.277L8.137 18.429L6.122 20.09L3.91 17.878L5.571 15.863L4.723 13.814L2.123 13.564L2.123 10.436L4.723 10.186L5.571 8.137L3.91 6.122L6.122 3.91L8.137 5.571Z'/><circle cx='12' cy='12' r='3'/>"
            }
            "back" => "<path d='m15 5-7 7 7 7'/>",
            "next" | "right" => "<path d='m9 5 7 7-7 7'/>",
            "expand" => "<path d='m7 8 5-5 5 5m-10 8 5 5 5-5M4 12h16'/>",
            "collapse" => "<path d='m7 3 5 5 5-5m-10 18 5-5 5 5M4 12h16'/>",
            "diff" => "<path d='M4 3h16v18H4zM12 3v18M6 8h4m-2-2v4m6 4h4'/>",
            "branch" => {
                "<circle cx='6' cy='5' r='2'/><circle cx='18' cy='5' r='2'/><circle cx='6' cy='19' r='2'/><path d='M6 7v10m12-10v3c0 4-12 0-12 6'/>"
            }
            "branch-add" => {
                "<circle cx='6' cy='5' r='2'/><circle cx='6' cy='19' r='2'/><path d='M6 7v10m0-3c0-4 12 0 12-5m0-7v6m-3-3h6'/>"
            }
            "computer" => {
                "<rect x='3' y='4' width='18' height='13' rx='1.5'/><path d='M8 21h8m-4-4v4'/>"
            }
            "cloud" => "<path d='M6 18a4 4 0 0 1-.8-7.9 7 7 0 0 1 13.5-1A4.5 4.5 0 0 1 18.5 18Z'/>",
            "head" => {
                "<circle cx='12' cy='12' r='7'/><circle cx='12' cy='12' r='2'/><path d='M12 2v4m0 12v4M2 12h4m12 0h4'/>"
            }
            "graph" => {
                "<circle cx='6' cy='4' r='2'/><circle cx='6' cy='20' r='2'/><circle cx='18' cy='12' r='2'/><path d='M6 6v12m0-10c8 0 12 0 12 2'/>"
            }
            "list" => "<path d='M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01'/>",
            "folder" => "<path d='M3 6h7l2 3h9v11H3zM3 6V4h7l2 2h8v3'/>",
            "repositories" => {
                "<rect x='3' y='3' width='7' height='7' rx='1.5'/><rect x='14' y='3' width='7' height='7' rx='1.5'/><rect x='3' y='14' width='7' height='7' rx='1.5'/><rect x='14' y='14' width='7' height='7' rx='1.5'/>"
            }
            "pin" => "<path d='M16 3l5 5-3 1-2 4v4l-2 2-9-9 2-2h4l4-2zM9 15l-6 6'/>",
            "pinned" => {
                "<path fill='black' d='M16 3l5 5-3 1-2 4v4l-2 2-9-9 2-2h4l4-2z'/><path d='m9 15-6 6'/>"
            }
            "terminal" => {
                "<rect x='2' y='4' width='20' height='16' rx='2'/><path d='m6 9 3 3-3 3m6 1h6'/>"
            }
            "wrap" => "<path d='M3 5h18M3 10h13a4 4 0 0 1 0 8h-5m3-3-3 3 3 3M3 15h4'/>",
            "checkout" => "<path d='M4 4h9v16H4m5-8h12m-4-4 4 4-4 4'/>",
            "commit" => "<path d='M3 12h5m8 0h5'/><circle cx='12' cy='12' r='4'/>",
            "tag" => "<path d='M3 3h8l10 10-8 8L3 11Z'/><circle cx='7.5' cy='7.5' r='1'/>",
            _ => return Ok(None),
        };
        Ok(Some(Cow::Owned(format!("<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24' fill='none' stroke='black' stroke-width='1.7' stroke-linecap='round' stroke-linejoin='round'>{body}</svg>").into_bytes())))
    }
    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}
pub fn icon(name: &str) -> gpui::Svg {
    svg()
        .path(format!("rustle/{name}"))
        .size(px(16.))
        .flex_shrink_0()
        .text_color(rgb(crate::desktop_theme::palette().text))
}
