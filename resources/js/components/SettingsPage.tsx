import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import type { Colours } from '../colours';
import Icon, { type Shape } from './Icon';
import SubPage from './SubPage';

const pages: { href: string; name: string; icon: Shape }[] = [
    { href: '/settings/bots', name: 'Bots', icon: 'robot' },
    { href: '/settings/trading', name: 'Trading', icon: 'auto' },
    { href: '/settings/strategies', name: 'Strategies', icon: 'decide' },
    { href: '/settings/appearance', name: 'Appearance', icon: 'palette' },
    { href: '/settings/two-factor', name: 'Two-step sign-in', icon: 'phone' },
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
            {pages.map(({ href, name, icon }) => (
                <Link key={href} href={href} aria-current={href === current ? 'page' : undefined}>
                    <Icon shape={icon} />
                    {name}
                </Link>
            ))}
        </nav>
    );

    return (
        <SubPage colours={colours} icon="settings" title="Settings" tabs={tabs}>
            {children}
        </SubPage>
    );
}
