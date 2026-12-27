use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            // Made up, and only ever sent to a pretend Claude.
            ("ANTHROPIC_API_KEY", "test-key"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            // Made up, and only ever sent to a pretend Kraken.
            ("KRAKEN_KEY", "test-key"),
            ("KRAKEN_SECRET", "dGVzdC1zZWNyZXQ="),
            ("LIVE_MAX_GBP", "200"),
            // Made up, and only ever sent to a pretend X.
            ("X_BEARER_TOKEN", "test-key"),
            ("X_API_KEY", "test-key"),
            ("PILOT_CAPITAL", "200"),
            ("PILOT_FEE_BPS", "80"),
            ("PILOT_POTS", "25:35,55:50"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}
