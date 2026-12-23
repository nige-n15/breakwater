use laravel::inertia;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    // Signing out then also hides pages from the back button.
    fn configure(&self, config: inertia::Config) -> inertia::Config {
        config.encrypt_history(true)
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
