//! The colours, for the light and for the dark look of Windows.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub dark: bool,
    pub background: u32,
    /// The graph, a row under the mouse, a button.
    pub raised: u32,
    pub hover: u32,
    pub border: u32,
    pub text: u32,
    pub secondary: u32,
    pub cpu: u32,
    pub memory: u32,
    pub good: u32,
    pub warning: u32,
    pub critical: u32,
    pub accent: u32,
    pub idle: u32,
}

impl Theme {
    pub const LIGHT: Theme = Theme {
        dark: false,
        background: 0xf9f9f9,
        raised: 0xffffff,
        hover: 0xededed,
        border: 0xdcdcdc,
        text: 0x1b1b1b,
        secondary: 0x5f5f5f,
        cpu: 0x257de0,
        memory: 0xf47230,
        good: 0x1e8e3e,
        warning: 0xb06000,
        critical: 0xc5221f,
        accent: 0x257de0,
        idle: 0x767676,
    };

    pub const DARK: Theme = Theme {
        dark: true,
        background: 0x2c2c2c,
        raised: 0x383838,
        hover: 0x454545,
        border: 0x4a4a4a,
        text: 0xffffff,
        secondary: 0xc5c5c5,
        cpu: 0x338ced,
        memory: 0xe76624,
        good: 0x6ccb7f,
        warning: 0xfcc451,
        critical: 0xff8a80,
        accent: 0x60a5fa,
        idle: 0x9a9a9a,
    };

    pub fn of(dark: bool) -> Theme {
        if dark {
            Theme::DARK
        } else {
            Theme::LIGHT
        }
    }
}
