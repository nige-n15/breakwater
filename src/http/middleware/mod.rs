mod handle_inertia_requests;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::models::User;

pub use handle_inertia_requests::HandleInertiaRequests;

/// Every signed-in route passes here, so a new action is blocked for read-only people
/// without its author having to remember. GET routes must not change anything.
#[middleware]
pub async fn block_read_only_changes(
    user: Authenticated<User>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    laravel::abort_if(user.read_only && !request.method().is_safe(), 403)?;

    Ok(next.run(request).await)
}
