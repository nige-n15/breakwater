import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';

import { original } from './colours';
import { followTheme } from './theme';

void createInertiaApp({
    serverHead: true,
    progress: {
        color: original.accent,
    },
});

if (typeof document !== 'undefined') {
    followTheme();
}

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
