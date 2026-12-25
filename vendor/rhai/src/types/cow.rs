//! Rgine addition: arrays and object maps that share their content until one copy changes.
//!
//! Script values have value semantics, so upstream copies a whole array or map whenever a
//! variable is read, passed or returned. Here a clone shares the content, and the first
//! mutable access of a shared container copies one level.
use super::dynamic::{AccessMode, Union};
use crate::{Dynamic, Shared};
#[cfg(feature = "no_std")]
use std::prelude::v1::*;
use std::{
    fmt,
    hash::{Hash, Hasher},
    ops::{Deref, DerefMut},
};

#[cfg(not(feature = "sync"))]
use std::cell::OnceCell;
#[cfg(feature = "sync")]
use std::sync::OnceLock as OnceCell;

/// What the recursive checks of the interpreter need to know about a container.
#[derive(Clone, Copy)]
pub struct Summary {
    /// Nested array items, map properties and string bytes.
    pub sizes: (usize, usize, usize),
    /// Every nested value is writable, and none is a function pointer, a shared value or a
    /// custom type. Only such content may be shared between clones.
    pub plain: bool,
    /// Every nested value is one that JSON can hold without a loss.
    pub data: bool,
}

impl Summary {
    pub const EMPTY: Self = Self {
        sizes: (0, 0, 0),
        plain: true,
        data: true,
    };

    /// _(internals)_ What `value` holds. The sizes do not count `value` itself.
    pub(crate) fn of(value: &Dynamic) -> Self {
        let none = (0, 0, 0);
        let (sizes, plain, data) = match value.0 {
            #[cfg(not(feature = "no_index"))]
            Union::Array(ref a, ..) => {
                let inner = a.summary();
                (inner.sizes, inner.plain, inner.data)
            }
            #[cfg(not(feature = "no_index"))]
            Union::Blob(ref b, ..) => ((b.len().saturating_add(1), 0, 0), true, false),
            #[cfg(not(feature = "no_object"))]
            Union::Map(ref m, ..) => {
                let inner = m.summary();
                (inner.sizes, inner.plain, inner.data)
            }
            Union::Str(ref s, ..) => ((0, 0, s.len()), true, true),
            Union::FnPtr(..) | Union::Variant(..) => (none, false, false),
            #[cfg(not(feature = "no_closure"))]
            Union::Shared(..) => (none, false, false),
            Union::Unit(..) | Union::Bool(..) | Union::Int(..) => (none, true, true),
            #[cfg(not(feature = "no_float"))]
            Union::Float(f, ..) => (none, true, f.is_finite()),
            _ => (none, true, false),
        };
        Self {
            sizes,
            plain: plain && matches!(value.access_mode(), AccessMode::ReadWrite),
            data: data && value.tag() == 0,
        }
    }

    fn add(&mut self, value: &Dynamic) {
        let Self { sizes, plain, data } = Self::of(value);
        // A container can name itself many times, so its size can exceed its memory.
        self.sizes.0 = self.sizes.0.saturating_add(sizes.0);
        self.sizes.1 = self.sizes.1.saturating_add(sizes.1);
        self.sizes.2 = self.sizes.2.saturating_add(sizes.2);
        self.plain &= plain;
        self.data &= data;
    }
}

/// The content of an array or an object map.
pub trait Container: Clone {
    fn summarize(&self) -> Summary;
}

#[cfg(not(feature = "no_index"))]
impl Container for crate::Array {
    fn summarize(&self) -> Summary {
        let mut summary = Summary::EMPTY;
        self.iter().for_each(|value| summary.add(value));
        summary.sizes.0 = summary.sizes.0.saturating_add(self.len());
        summary
    }
}

#[cfg(not(feature = "no_object"))]
impl Container for crate::Map {
    fn summarize(&self) -> Summary {
        let mut summary = Summary::EMPTY;
        self.values().for_each(|value| summary.add(value));
        summary.sizes.1 = summary.sizes.1.saturating_add(self.len());
        summary
    }
}

impl Dynamic {
    /// _(internals)_ Whether a conversion to JSON and back returns an equal value: `()`,
    /// booleans, integers, finite floats, strings, and arrays and maps of them, without tags.
    #[must_use]
    pub fn is_json_data(&self) -> bool {
        let summary = Summary::of(self);
        summary.plain && summary.data
    }
}

#[derive(Clone)]
struct Inner<T> {
    value: T,
    /// Kept until the next mutable access. A nested value can change only through a mutable
    /// access of every container around it, so this is never out of date.
    summary: OnceCell<Summary>,
}

/// _(internals)_ A container that is copied when it changes.
pub struct Cow<T: Container>(Shared<Inner<T>>);

impl<T: Container> Cow<T> {
    #[inline]
    pub fn new(value: T) -> Self {
        Self(Shared::new(Inner {
            value,
            summary: OnceCell::new(),
        }))
    }

    #[inline]
    pub fn summary(&self) -> Summary {
        *self.0.summary.get_or_init(|| self.0.value.summarize())
    }

    /// Take the content, or copy it if another value shares it.
    #[inline]
    pub fn into_inner(self) -> T {
        Shared::try_unwrap(self.0).map_or_else(|shared| shared.value.clone(), |inner| inner.value)
    }
}

impl<T: Container> Clone for Cow<T> {
    fn clone(&self) -> Self {
        if self.summary().plain {
            Self(self.0.clone())
        } else {
            // Cloning constants makes their nested values writable, and closures keep the
            // variables they capture. Both need the full copy.
            Self::new(self.0.value.clone())
        }
    }
}

impl<T: Container> Deref for Cow<T> {
    type Target = T;

    #[inline(always)]
    fn deref(&self) -> &T {
        &self.0.value
    }
}

impl<T: Container> DerefMut for Cow<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        let inner = Shared::make_mut(&mut self.0);
        inner.summary.take();
        &mut inner.value
    }
}

impl<T: Container> AsRef<T> for Cow<T> {
    #[inline(always)]
    fn as_ref(&self) -> &T {
        self
    }
}

impl<T: Container> AsMut<T> for Cow<T> {
    #[inline(always)]
    fn as_mut(&mut self) -> &mut T {
        self
    }
}

impl<T: Container> From<T> for Cow<T> {
    #[inline(always)]
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl<T: Container + Hash> Hash for Cow<T> {
    #[inline(always)]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.value.hash(state);
    }
}

impl<T: Container + fmt::Debug> fmt::Debug for Cow<T> {
    #[inline(always)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0.value, f)
    }
}
