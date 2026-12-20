use laravel::prelude::*;
use laravel::routing::resource;

use crate::http::handlers::{alerts, channels, mails, sites, status, traces};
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
        resource!(sites);
        route.get("/sites/{site}/checks", sites::checks);
        resource!(channels);
        route.post("/channels/{channel}/test", channels::test);
        resource!(alerts::{index, store, destroy});
    });
}
