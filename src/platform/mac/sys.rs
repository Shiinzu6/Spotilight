//! Les noms de Win32 utilisés par le code partagé, avec un comportement macOS.
//! Les coordonnées restent en pixels physiques et les couleurs en BGRA prémultiplié.
#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms)]

pub mod Foundation {
    use std::ffi::c_void;
    pub type HWND = *mut c_void;
    pub type HANDLE = *mut c_void;
    pub type WPARAM = usize;
    pub type LPARAM = isize;
    pub type LRESULT = isize;
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RECT {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct POINT {
        pub x: i32,
        pub y: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SIZE {
        pub cx: i32,
        pub cy: i32,
    }
}

pub mod Graphics {
    pub mod Gdi {
        pub use crate::platform::mac::{gdi::*, text::*, window::gdi::*};
    }
}

pub mod UI {
    pub mod HiDpi {
        pub use crate::platform::mac::window::GetDpiForWindow;
    }
    pub mod WindowsAndMessaging {
        pub use crate::platform::mac::window::messages::*;
    }
    pub mod Input {
        pub mod KeyboardAndMouse {
            pub use crate::platform::mac::window::input::*;
        }
    }
}
