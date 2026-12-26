//! C interface for the app. Handles are used from one thread at a time; text and data given back is freed with
//! `inscene_free`. A failure inside never takes the app down: calls return -1 or null instead.

pub mod people;
pub mod scene;
pub mod title;
pub mod vision;

use std::ffi::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};

use title::{Person, Title};
use vision::{Result, Vision};

fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err("internal error".into()))
}

unsafe fn bytes<'a>(data: *const u8, length: usize) -> &'a [u8] {
    if data.is_null() || length == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(data, length)
    }
}

unsafe fn report(message: &str, into: *mut c_char, capacity: usize) {
    if into.is_null() || capacity == 0 {
        return;
    }
    let mut length = message.len().min(capacity - 1);
    while !message.is_char_boundary(length) {
        length -= 1;
    }
    std::ptr::copy_nonoverlapping(message.as_ptr(), into.cast(), length);
    *into.add(length) = 0;
}

unsafe fn give(data: Vec<u8>, length: *mut usize) -> *mut u8 {
    if length.is_null() {
        return std::ptr::null_mut();
    }
    let data = data.into_boxed_slice();
    *length = data.len();
    Box::into_raw(data).cast()
}

#[no_mangle]
pub unsafe extern "C" fn inscene_free(data: *mut u8, length: usize) {
    if !data.is_null() {
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, length)));
    }
}

/// Reads the face models. Null on failure, with the reason in `error`.
#[no_mangle]
pub unsafe extern "C" fn inscene_vision_open(zip: *const u8, length: usize, error: *mut c_char, capacity: usize) -> *mut Vision {
    match guarded(|| Vision::from_zip(bytes(zip, length))) {
        Ok(vision) => Box::into_raw(Box::new(vision)),
        Err(message) => {
            report(&message, error, capacity);
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn inscene_vision_close(vision: *mut Vision) {
    if !vision.is_null() {
        drop(Box::from_raw(vision));
    }
}

/// `people` is a JSON list of `{name, role, tmdbId}` in billing order.
#[no_mangle]
pub unsafe extern "C" fn inscene_title_new(duration_ms: i64, people: *const u8, length: usize) -> *mut Title {
    guarded(|| {
        let people: Vec<Person> = serde_json::from_slice(bytes(people, length)).map_err(|e| e.to_string())?;
        Ok(Box::into_raw(Box::new(Title::new(duration_ms, people))))
    })
    .unwrap_or(std::ptr::null_mut())
}

/// Reopens what `inscene_title_save` gave. Null when it cannot be read.
#[no_mangle]
pub unsafe extern "C" fn inscene_title_load(saved: *const u8, length: usize) -> *mut Title {
    guarded(|| Ok(Box::into_raw(Box::new(Title::load(bytes(saved, length))?)))).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn inscene_title_close(title: *mut Title) {
    if !title.is_null() {
        drop(Box::from_raw(title));
    }
}

/// 1 when the picture shows a face, 0 when it does not, -1 on failure.
#[no_mangle]
pub unsafe extern "C" fn inscene_title_portrait(title: *mut Title, vision: *mut Vision, person: i32, jpeg: *const u8, length: usize, error: *mut c_char, capacity: usize) -> i32 {
    let (Some(title), Some(vision)) = (title.as_mut(), vision.as_mut()) else { return -1 };
    match guarded(|| title.add_portrait(vision, person as usize, bytes(jpeg, length))) {
        Ok(found) => found as i32,
        Err(message) => {
            report(&message, error, capacity);
            -1
        }
    }
}

/// How many usable faces the frame shows, or -1 on failure.
#[no_mangle]
pub unsafe extern "C" fn inscene_title_frame(title: *mut Title, vision: *mut Vision, time_ms: i64, jpeg: *const u8, length: usize, error: *mut c_char, capacity: usize) -> i32 {
    let (Some(title), Some(vision)) = (title.as_mut(), vision.as_mut()) else { return -1 };
    match guarded(|| title.add_frame(vision, time_ms, bytes(jpeg, length))) {
        Ok(faces) => faces as i32,
        Err(message) => {
            report(&message, error, capacity);
            -1
        }
    }
}

/// Works out who is who. Returns how many groups of faces have a name, or -1.
#[no_mangle]
pub unsafe extern "C" fn inscene_title_solve(title: *mut Title) -> i32 {
    let Some(title) = title.as_mut() else { return -1 };
    guarded(|| Ok(title.solve() as i32)).unwrap_or(-1)
}

/// `actual` below zero means nobody in the cast. Returns 1 when something changed.
#[no_mangle]
pub unsafe extern "C" fn inscene_title_fix(title: *mut Title, time_ms: i64, person: i32, actual: i32) -> i32 {
    let Some(title) = title.as_mut() else { return -1 };
    guarded(|| Ok(title.fix(time_ms, person as usize, usize::try_from(actual).ok()) as i32)).unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn inscene_title_timeline(title: *const Title, length: *mut usize) -> *mut u8 {
    let Some(title) = title.as_ref() else { return std::ptr::null_mut() };
    guarded(|| Ok(title.timeline_json().into_bytes())).map_or(std::ptr::null_mut(), |data| give(data, length))
}

#[no_mangle]
pub unsafe extern "C" fn inscene_title_document(title: *const Title, unix_seconds: i64, length: *mut usize) -> *mut u8 {
    let Some(title) = title.as_ref() else { return std::ptr::null_mut() };
    guarded(|| Ok(title.document_json(unix_seconds).into_bytes())).map_or(std::ptr::null_mut(), |data| give(data, length))
}

#[no_mangle]
pub unsafe extern "C" fn inscene_title_save(title: *const Title, length: *mut usize) -> *mut u8 {
    let Some(title) = title.as_ref() else { return std::ptr::null_mut() };
    guarded(|| title.save()).map_or(std::ptr::null_mut(), |data| give(data, length))
}
