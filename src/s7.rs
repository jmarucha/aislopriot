#![allow(dead_code, non_camel_case_types)]

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_double, c_void};

#[repr(C)]
pub struct s7_scheme {
    _private: [u8; 0],
}

#[repr(C)]
pub struct s7_cell {
    _private: [u8; 0],
}

pub type s7_pointer = *mut s7_cell;
pub type s7_int = i64;
pub type s7_double = c_double;
pub type s7_function = unsafe extern "C" fn(sc: *mut s7_scheme, args: s7_pointer) -> s7_pointer;

extern "C" {
    pub fn s7_init() -> *mut s7_scheme;
    pub fn s7_free(sc: *mut s7_scheme);

    pub fn s7_f(sc: *mut s7_scheme) -> s7_pointer;
    pub fn s7_t(sc: *mut s7_scheme) -> s7_pointer;
    pub fn s7_nil(sc: *mut s7_scheme) -> s7_pointer;
    pub fn s7_unspecified(sc: *mut s7_scheme) -> s7_pointer;

    pub fn s7_eval_c_string(sc: *mut s7_scheme, str: *const c_char) -> s7_pointer;
    pub fn s7_load_c_string(
        sc: *mut s7_scheme,
        content: *const c_char,
        bytes: s7_int,
    ) -> s7_pointer;
    pub fn s7_call(sc: *mut s7_scheme, func: s7_pointer, args: s7_pointer) -> s7_pointer;
    pub fn s7_apply_function(sc: *mut s7_scheme, fnc: s7_pointer, args: s7_pointer) -> s7_pointer;
    pub fn s7_name_to_value(sc: *mut s7_scheme, name: *const c_char) -> s7_pointer;

    pub fn s7_define_function(
        sc: *mut s7_scheme,
        name: *const c_char,
        fnc: s7_function,
        required_args: s7_int,
        optional_args: s7_int,
        rest_arg: bool,
        doc: *const c_char,
    ) -> s7_pointer;

    pub fn s7_define_variable(
        sc: *mut s7_scheme,
        name: *const c_char,
        value: s7_pointer,
    ) -> s7_pointer;

    pub fn s7_gc_protect(sc: *mut s7_scheme, x: s7_pointer) -> s7_int;
    pub fn s7_gc_unprotect_at(sc: *mut s7_scheme, loc: s7_int);

    pub fn s7_is_null(sc: *mut s7_scheme, p: s7_pointer) -> bool;
    pub fn s7_is_boolean(x: s7_pointer) -> bool;
    pub fn s7_boolean(sc: *mut s7_scheme, x: s7_pointer) -> bool;

    pub fn s7_is_pair(p: s7_pointer) -> bool;
    pub fn s7_cons(sc: *mut s7_scheme, a: s7_pointer, b: s7_pointer) -> s7_pointer;
    pub fn s7_car(p: s7_pointer) -> s7_pointer;
    pub fn s7_cdr(p: s7_pointer) -> s7_pointer;
    pub fn s7_cadr(p: s7_pointer) -> s7_pointer;
    pub fn s7_caddr(p: s7_pointer) -> s7_pointer;
    pub fn s7_cdddr(p: s7_pointer) -> s7_pointer;

    pub fn s7_is_list(sc: *mut s7_scheme, p: s7_pointer) -> bool;
    pub fn s7_list_length(sc: *mut s7_scheme, a: s7_pointer) -> s7_int;
    pub fn s7_list_ref(sc: *mut s7_scheme, lst: s7_pointer, num: s7_int) -> s7_pointer;
    pub fn s7_list_set(
        sc: *mut s7_scheme,
        lst: s7_pointer,
        num: s7_int,
        val: s7_pointer,
    ) -> s7_pointer;

    pub fn s7_is_string(p: s7_pointer) -> bool;
    pub fn s7_string(p: s7_pointer) -> *const c_char;
    pub fn s7_make_string(sc: *mut s7_scheme, str: *const c_char) -> s7_pointer;

    pub fn s7_is_number(p: s7_pointer) -> bool;
    pub fn s7_is_integer(p: s7_pointer) -> bool;
    pub fn s7_integer(p: s7_pointer) -> s7_int;
    pub fn s7_make_integer(sc: *mut s7_scheme, num: s7_int) -> s7_pointer;
    pub fn s7_is_real(p: s7_pointer) -> bool;
    pub fn s7_make_real(sc: *mut s7_scheme, num: s7_double) -> s7_pointer;
    pub fn s7_number_to_real(sc: *mut s7_scheme, x: s7_pointer) -> s7_double;

    pub fn s7_is_symbol(p: s7_pointer) -> bool;
    pub fn s7_symbol_name(p: s7_pointer) -> *const c_char;
    pub fn s7_make_symbol(sc: *mut s7_scheme, name: *const c_char) -> s7_pointer;

    pub fn s7_is_procedure(x: s7_pointer) -> bool;
    pub fn s7_error(sc: *mut s7_scheme, type_: s7_pointer, info: s7_pointer) -> s7_pointer;

    pub fn s7_open_output_string(sc: *mut s7_scheme) -> s7_pointer;
    pub fn s7_get_output_string(sc: *mut s7_scheme, out_port: s7_pointer) -> *const c_char;
    pub fn s7_set_current_error_port(sc: *mut s7_scheme, port: s7_pointer) -> s7_pointer;
    pub fn s7_close_output_port(sc: *mut s7_scheme, port: s7_pointer);

    pub fn s7_object_to_c_string(sc: *mut s7_scheme, obj: s7_pointer) -> *mut c_char;
}

pub unsafe fn ptr_to_string(p: s7_pointer) -> Option<String> {
    if s7_is_string(p) {
        let c = s7_string(p);
        if !c.is_null() {
            return Some(CStr::from_ptr(c).to_string_lossy().into_owned());
        }
    }
    None
}

pub unsafe fn ptr_to_symbol_name(p: s7_pointer) -> Option<String> {
    if s7_is_symbol(p) {
        let c = s7_symbol_name(p);
        if !c.is_null() {
            return Some(CStr::from_ptr(c).to_string_lossy().into_owned());
        }
    }
    None
}

pub unsafe fn make_string(sc: *mut s7_scheme, s: &str) -> s7_pointer {
    let cs = CString::new(s).unwrap_or_else(|_| CString::new("").unwrap());
    s7_make_string(sc, cs.as_ptr())
}

pub unsafe fn make_symbol(sc: *mut s7_scheme, s: &str) -> s7_pointer {
    let cs = CString::new(s).unwrap_or_else(|_| CString::new("").unwrap());
    s7_make_symbol(sc, cs.as_ptr())
}

pub unsafe fn load_c_str(sc: *mut s7_scheme, code: &str) -> s7_pointer {
    let cs = CString::new(code).expect("NUL in Scheme source");
    s7_load_c_string(sc, cs.as_ptr(), code.len() as s7_int)
}

pub unsafe fn eval_c_str(sc: *mut s7_scheme, code: &str) -> s7_pointer {
    let cs = CString::new(code).expect("NUL in Scheme source");
    s7_eval_c_string(sc, cs.as_ptr())
}

pub unsafe fn define_fn(
    sc: *mut s7_scheme,
    name: &str,
    fnc: s7_function,
    req: i64,
    opt: i64,
    rest: bool,
) {
    let cname = CString::new(name).unwrap();
    let cdoc = CString::new(name).unwrap();
    s7_define_function(sc, cname.as_ptr(), fnc, req, opt, rest, cdoc.as_ptr());
}

pub unsafe fn name_to_value(sc: *mut s7_scheme, name: &str) -> s7_pointer {
    let cname = CString::new(name).unwrap();
    s7_name_to_value(sc, cname.as_ptr())
}

extern "C" {
    fn free(p: *mut c_void);
}

pub unsafe fn object_to_string(sc: *mut s7_scheme, obj: s7_pointer) -> String {
    let p = s7_object_to_c_string(sc, obj);
    if p.is_null() {
        return String::new();
    }
    let s = CStr::from_ptr(p).to_string_lossy().into_owned();
    free(p as *mut c_void);
    s
}
