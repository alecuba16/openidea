//! Endpoints tool window, the EndpointsView.tsx slice: the project's HTTP
//! routes (Spring, Flask, FastAPI, Laravel, Symfony, plugin providers),
//! grouped by module, with Module / Type / Framework filter menus, a
//! search input and a details pane (HTTP Client / Documentation tabs).
//! The reference's parsers live in the TS http-client feature; this port
//! carries the same text-scan approach in Rust, fed by the route-source
//! scans the backend already ships (ops/routes.rs).

mod aspnet;
pub mod model;

mod window;

pub use model::{
    EndpointEntry, EndpointRow, EndpointState, FilterKind, all_modules, endpoint_rows, filter_endpoints,
    visible_endpoints,
};
pub use window::{EndpointsToolWindow, EndpointsToolWindowEvent, load_endpoints, submit_request};
