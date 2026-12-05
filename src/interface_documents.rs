use super::{UiDocument, UiLink};

pub(crate) fn document(link: UiLink) -> UiDocument {
    let (title, lines, web_policies) = match link {
        UiLink::Documentation => ("Documentation", DOCUMENTATION, false),
        UiLink::Privacy => ("Privacy", PRIVACY, true),
        UiLink::Terms => ("Terms", TERMS, false),
        UiLink::License => ("License", LICENSE, false),
        UiLink::Website | UiLink::Github | UiLink::Store | UiLink::Community => {
            ("About PixShell", ABOUT, false)
        }
    };
    UiDocument {
        title: title.into(),
        lines: lines.iter().map(|line| (*line).into()).collect(),
        web_policies,
    }
}

const DOCUMENTATION: &[&str] = &[
    "PixShell opens with a curved journey and a looping guide. You can pause, step forward or backward, replay from the beginning, or skip to Flight while the journey continues.",
    "Open Flight to set journey speed, stop or restart the journey, or return to your starting position. A stopped journey leaves you in manual control.",
    "With the default keys, use W and S to move forward or back, A and D to move sideways, and E and Q to rise or descend.",
    "Use the arrow keys to look around or hold the right mouse button and move the mouse. Z and C roll the view. Steering or moving takes over from the automated journey.",
    "Hold Shift to boost. Hold Ctrl for long-range cruise. Combine them for the fastest manual travel. Use J to toggle the journey, or minus and equals to change its speed. Home resets flight.",
    "The left circular menu opens Guide, Flight, Controls, Display, and About. Use Hide controls beside Minimize to watch the sky alone. Select Show controls to pick up where you left off. F1 replays the guide and F2 toggles the controls with default bindings.",
    "Controls opens Keyboard or Mouse. In Keyboard, choose an action and press its new key. Use Esc to cancel capture, except when assigning the Exit key. Reset restores the defaults. Changes are saved on this device. Mouse shows how to steer over the sky.",
    "Tab and Shift+Tab move focus. Enter activates the focused control. Windows accessibility clients can read control names and the guide or page description.",
    "Drag the title bar to move the window, or drag an edge or corner to resize it. The normal minimum is 640 × 480 logical pixels. PixShell allows a smaller window where the display work area cannot fit that size. The top-right controls minimize, maximize, restore, or close the window.",
    "Display shows the normal window minimum, current physical frame size, Windows scaling, and active renderer. Select Interface scale to cycle 85%, 100%, 125%, and 150%. The scale is saved on this device. PixShell fits the interface to the available space. The setting changes the controls and text while the renderer continues drawing at the client area's physical resolution.",
    "The sky changes as you travel through newly generated regions. Light from a close galaxy bends outward around the view. Galaxy shapes resolve as they grow in view. Flight keeps a fixed field of view.",
    "Desktop launch options include --mode gpu for Direct3D 11 and --mode cpu for software rendering. Use --manual to start at the controls or --help to see all launch options.",
    "About reports the official web release status. Choose Live PixShell to open the verified edition when available. Return to PixShell resumes your desktop journey.",
    "The Project group in About links to the live edition, Community, source code, and Microsoft Store. The Policies group opens Privacy, Terms, and License.",
];

const PRIVACY: &[&str] = &[
    "The desktop universe, camera movement, and graphics run on this device. Native flight requires no account. PixShell stores your shortcuts and Windows interface scale under your local Windows profile.",
    "Builds configured for the official live edition request its public version marker over HTTPS. The check sends ordinary connection information and the PixShell user agent. It leaves out shortcut settings and flight data.",
    "Live PixShell uses a separate Microsoft Edge WebView2 profile on this device. It keeps site data such as the web interface scale. The browser edition stores that choice in its own browser profile. The official live host receives ordinary web connection information when it opens.",
    "Community opens the PixShell community page in your browser. The GitHub and Store buttons open external services that handle activity under their own published terms. Read privacy notice online opens the PixShell policy.",
];

const TERMS: &[&str] = &[
    "The official PixShell Web edition is free to run in a compatible browser. It requires WebAssembly and enough memory for the selected render size. Availability can vary with the browser, device, and connection.",
    "PixShell generates a universe for exploration. Its objects, colours, distances, and motions are part of the simulation and may vary between sessions.",
    "The License page explains how you can use and share the original PixShell code. Third-party components have their own terms.",
    "Microsoft Store opens the listing for the free Windows edition of PixShell.",
];

const LICENSE: &[&str] = &[
    "Copyright 2026 Thienpont Kevin. The original PixShell code is available under the MIT License.",
    "Project on GitHub opens the source repository and its LICENSE file. The MIT License allows reuse and distribution with the copyright and license notices preserved.",
    "Third-party components retain their own licenses. COPYRIGHT.md identifies upstream notices for Microsoft's Windows bindings, WebView2 bindings, Serde, and Serde JSON. Cargo.lock records the versions in this build.",
];

const ABOUT: &[&str] =
    &["Choose Documentation, Privacy, Terms, or License in About to read them in PixShell."];
