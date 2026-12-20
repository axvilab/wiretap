use laravel::prelude::*;

use crate::http::handlers::{mails, status, traces};
use crate::http::middleware::require_password;

pub fn routes(route: &mut Router) {
    route.middleware(require_password).group(|route| {
        route.get("/status", status::show);
        route.get("/traces", traces::index);
        route.get("/traces/{trace}", traces::show);
        route.get("/mails", mails::index);
        route.get("/mails/{mail}", mails::show);
        route.get("/mails/{mail}/raw", mails::raw);
        route.get("/mails/{mail}/attachments/{n}", mails::attachment);
    });
}
