use crate::*;

pub(crate) static REFRESH_ICON: Icon = Icon {
    name: "wepics-refresh",
    view: 16.0,
    body: r#"<path d="M13.25 8A5.25 5.25 0 1 1 11.71 4.18" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><path d="M12.1 2.4V5.6H8.9" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};


pub(crate) static BACK_ICON: Icon = Icon {
    name: "wepics-back",
    view: 16.0,
    body: r#"<path d="M13 8H3M7 4L3 8L7 12" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};


pub(crate) static FORWARD_ICON: Icon = Icon {
    name: "wepics-forward",
    view: 16.0,
    body: r#"<path d="M3 8H13M9 4L13 8L9 12" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};


pub(crate) static UP_ICON: Icon = Icon {
    name: "wepics-up",
    view: 16.0,
    body: r#"<path d="M8 13V3M4 7L8 3L12 7" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};


pub(crate) static HOME_ICON: Icon = Icon {
    name: "wepics-home",
    view: 16.0,
    body: r#"<path d="M2.5 7.5L8 2.7L13.5 7.5M4 6.8V13.2H12V6.8M6.6 13.2V9.6H9.4V13.2" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
