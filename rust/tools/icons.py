"""Writes src/icons.rs from the Phosphor icons (MIT) that the C# version's pages use. Run it after adding a name."""
import re
NAMES = ["Books", "CalendarBlank", "Pulse", "Heart", "Gear", "Monitor", "MagnifyingGlass", "List", "BookOpen",
         "GithubLogo", "SignOut", "Info", "ClockCounterClockwise", "Prohibit", "Funnel", "SortAscending",
         "CheckCircle", "WarningCircle", "DownloadSimple", "Plus", "Trash", 
         "Question", "CaretLeft", "CaretRight", "CaretUp", "CaretDown", "ArrowCircleUp", "SkipForward", "CheckSquare", "PencilSimple", "FolderOpen", "ArrowsClockwise", "Bookmark", "User"]
folder = "../fe/node_modules/@phosphor-icons/vue/dist/icons/"
out = ['//! The icons of the C# version: Phosphor (MIT license). Made by tools/icons.py.\n\nuse maud::{Markup, html};\n\n#[derive(Clone, Copy, Debug)]\npub enum Icon {']
out += [f"    {n}," for n in sorted(NAMES)]
out += ["    BookmarkFill,"]
out += ["}\n\nimpl Icon {\n    fn path(self) -> &'static str {\n        match self {"]
for n in sorted(NAMES):
    s = open(f"{folder}Ph{n}.vue.mjs").read()
    key = re.search(r"(\w+) = \{ key: 4 \}", s).end()
    d = re.search(r'd: "([^"]+)"', s[key:]).group(1)
    out.append(f'            Self::{n} => "{d}",')
# A bookmark that is filled in: monitored
s = open(f"{folder}PhBookmark.vue.mjs").read()
d = re.search(r'd: "([^"]+)"', s[re.search(r"(\w+) = \{ key: 2 \}", s).end():]).group(1)
out.append(f'            Self::BookmarkFill => "{d}",')
out.append('''        }
    }
}

/// Only for the eyes: what it stands for is always written next to it, or on the button around it.
pub fn icon(icon: Icon) -> Markup {
    html! {
        svg viewBox="0 0 256 256" width="1em" height="1em" fill="currentColor" aria-hidden="true" {
            path d=(icon.path());
        }
    }
}''')
open("src/icons.rs", "w").write("\n".join(out) + "\n")
