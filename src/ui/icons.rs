//! Line icons for what subagents and processes do, drawn in the colour of their element.

use rune::Icon;

/// A star of long and short rays: a general subagent.
pub static SPARK: Icon = Icon {
    name: "spark",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2.8V21.2M2.8 12H21.2M7.2 7.2L16.8 16.8M16.8 7.2L7.2 16.8"/></g>"#,
};

/// Looks for things.
pub static LENS: Icon = Icon {
    name: "lens",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="10.4" cy="10.4" r="6.6"/><path d="M15.3 15.3L20.8 20.8"/></g>"#,
};

/// Reads the web.
pub static GLOBE: Icon = Icon {
    name: "globe",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.2"/><ellipse cx="12" cy="12" rx="4" ry="9.2"/><path d="M2.8 12H21.2"/></g>"#,
};

/// Checks work.
pub static TICK: Icon = Icon {
    name: "tick",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3.8 12.8L9.3 18.2L20.4 6"/></g>"#,
};

/// A command line.
pub static SHELL: Icon = Icon {
    name: "shell",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.4 5.8L10.6 12L4.4 18.2M12.8 18.6H20"/></g>"#,
};

/// Builds.
pub static GEAR: Icon = Icon {
    name: "gear",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9.39 5.83L9.93 2.73L14.07 2.73L14.61 5.83L16.04 6.65L18.99 5.57L21.07 9.16L18.65 11.17L18.65 12.83L21.07 14.84L18.99 18.43L16.04 17.35L14.61 18.17L14.07 21.27L9.93 21.27L9.39 18.17L7.96 17.35L5.01 18.43L2.93 14.84L5.35 12.83L5.35 11.17L2.93 9.16L5.01 5.57L7.96 6.65Z"/><circle cx="12" cy="12" r="2.7"/></g>"#,
};

/// A tool server.
pub static PLUG: Icon = Icon {
    name: "plug",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8.6 2.6V7.4M15.4 2.6V7.4M5.4 7.6H18.6V10.6A6.6 6.6 0 0 1 5.4 10.6ZM12 17.4V21.4"/></g>"#,
};

/// Draws.
pub static PEN: Icon = Icon {
    name: "pen",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3.6 20.4L4.9 15.3L16 4.2A2.1 2.1 0 0 1 19 4.2L19.8 5A2.1 2.1 0 0 1 19.8 8L8.7 19.1ZM13.6 6.6L17.4 10.4"/></g>"#,
};

/// Version control.
pub static FORK: Icon = Icon {
    name: "fork",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="6.8" cy="5.2" r="2.5"/><circle cx="6.8" cy="18.8" r="2.5"/><circle cx="17.4" cy="7.6" r="2.5"/><path d="M6.8 7.7V16.3M17.4 10.1C17.4 14.4 6.8 11.8 6.8 16.3"/></g>"#,
};

/// Any other program.
pub static CUBE: Icon = Icon {
    name: "cube",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2.7L20.1 7.35V16.65L12 21.3L3.9 16.65V7.35ZM3.9 7.35L12 12L20.1 7.35M12 12V21.3"/></g>"#,
};
