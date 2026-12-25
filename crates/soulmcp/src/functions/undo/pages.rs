//! The way back of a change on a page of a plugin. It goes through the same rights and questions as the
//! change itself, and by the versions of the values: what has changed since is not overwritten.

use super::super::pages::{KIND, check_back, take_back};
use super::Way;

pub const WAY: Way = Way {
    kind: KIND,
    check: check_back,
    back: |call, _, data| take_back(call, data),
};
