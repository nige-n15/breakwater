import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { palette, type Colours } from '../colours';
import Edition from './Edition';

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
    return (
        <div className="page" style={palette(colours)}>
            <div className="deep">
                <header className="wide top">
                    <b className="brand">Breakwater</b>
                    <Edition />
                    <Link className="plain back" href="/">
                        Back
                    </Link>
                </header>
                <div className="wide intro">
                    <h1>Settings</h1>
                    <nav className="tabs" aria-label="Settings">
                        {pages.map(({ href, name }) => (
                            <Link key={href} href={href} aria-current={href === current ? 'page' : undefined}>
                                {name}
                            </Link>
                        ))}
                    </nav>
                </div>
            </div>
            <main className="wide appearance">{children}</main>
        </div>
    );
}
