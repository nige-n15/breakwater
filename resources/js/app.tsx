import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';

import { original } from './colours';

void createInertiaApp({
    serverHead: true,
    progress: {
        color: original.accent,
    },
});

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
