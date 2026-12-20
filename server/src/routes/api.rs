use laravel::prelude::*;

use crate::http::handlers::{status, traces};
use crate::http::middleware::require_password;

pub fn routes(route: &mut Router) {
    route.middleware(require_password).group(|route| {
        route.get("/status", status::show);
        route.get("/traces", traces::index);
        route.get("/traces/{trace}", traces::show);
    });
}
