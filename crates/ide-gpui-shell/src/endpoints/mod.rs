//! Endpoints tool window, the EndpointsView.tsx slice: the project's HTTP
//! routes (Spring, Flask, FastAPI, Laravel, Symfony, plugin providers),
//! grouped by module, with Module / Type / Framework filter menus, a
//! search input and a details pane (HTTP Client / Documentation tabs).
//! The reference's parsers live in the TS http-client feature; this port
//! carries the same text-scan approach in Rust, fed by the route-source
//! scans the backend already ships (ops/routes.rs).

mod aspnet;
// Feign shape readers ported from TS, not yet consumed: the editor
// navigation-provider seam that wires them (feignNavigation.ts) does not
// exist in the shell yet (see feign.rs).
#[allow(dead_code)]
mod feign;
pub mod model;
#[allow(dead_code)]
mod spring_source;

mod window;

pub use model::{
    EndpointEntry, EndpointRow, EndpointState, FilterKind, all_modules, endpoint_rows, filter_endpoints,
    visible_endpoints,
};
pub use window::{EndpointsToolWindow, EndpointsToolWindowEvent, load_endpoints, submit_request};
