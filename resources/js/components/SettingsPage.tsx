import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { palette, type Colours } from '../colours';
import Icon, { type Shape } from './Icon';
import Navigation from './Navigation';

const pages: { href: string; name: string; icon: Shape }[] = [
    { href: '/settings/trading', name: 'Trading', icon: 'auto' },
    { href: '/settings/bots', name: 'Bots', icon: 'robot' },
    { href: '/settings/strategies', name: 'Strategies', icon: 'decide' },
    { href: '/settings/appearance', name: 'Appearance', icon: 'palette' },
    { href: '/settings/two-factor', name: 'Two-step', icon: 'phone' },
];

export default function SettingsPage({
    colours,
    current,
    ask,
    children,
}: {
    colours: Colours | null;
    current: string;
    ask?: ReactNode;
    children: ReactNode;
}) {
    const tabs = (
        <nav className="tabs" aria-label="Settings">
            {pages.map(({ href, name, icon }) => (
                <Link key={href} href={href} aria-current={href === current ? 'page' : undefined}>
                    <Icon shape={icon} />
                    {name}
                </Link>
            ))}
        </nav>
    );

    return (
        <div className="page watchroom" style={palette(colours)}>
            <Navigation current="Settings">{ask}</Navigation>
            <main className="sheet">
                <h1>Settings</h1>
                {tabs}
                {children}
            </main>
        </div>
    );
}
