import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import type { Colours } from '../colours';
import SubPage from './SubPage';

const pages = [
    { href: '/settings/appearance', name: 'Appearance' },
    { href: '/settings/two-factor', name: 'Two-step sign-in' },
];

export default function SettingsPage({
    colours,
    current,
    children,
}: {
    colours: Colours | null;
    current: string;
    children: ReactNode;
}) {
    const tabs = (
        <nav className="tabs" aria-label="Settings">
            {pages.map(({ href, name }) => (
                <Link key={href} href={href} aria-current={href === current ? 'page' : undefined}>
                    {name}
                </Link>
            ))}
        </nav>
    );

    return (
        <SubPage colours={colours} title="Settings" tabs={tabs}>
            {children}
        </SubPage>
    );
}
