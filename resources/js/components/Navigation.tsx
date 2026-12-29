import { Link, router } from '@inertiajs/react';
import type { ReactNode } from 'react';

import Brand from './Brand';
import Icon from './Icon';

const views = [
    { name: 'The Market', icon: 'chart', href: '/' },
    { name: 'Your Account', icon: 'real', href: '/?view=account' },
] as const;

export default function Navigation({
    current,
    hasAccount = true,
    children,
}: {
    current: 'The Market' | 'Your Account' | 'Settings';
    hasAccount?: boolean;
    children?: ReactNode;
}) {
    const settings = current === 'Settings';
    return (
        <header className="navigation">
            <Brand />
            <nav className="tabs" aria-label={hasAccount ? 'What to show' : 'Main'}>
                {views.map(({ name, icon, href }) => {
                    if (!hasAccount && name === 'Your Account') return null;
                    const label = (
                        <>
                            <Icon shape={icon} />
                            {name}
                        </>
                    );
                    return settings ? (
                        <Link key={name} href={href}>
                            {label}
                        </Link>
                    ) : (
                        <button
                            key={name}
                            aria-pressed={current === name}
                            onClick={() => router.replace({ url: href, preserveState: true })}
                        >
                            {label}
                        </button>
                    );
                })}
                <Link href="/settings/trading" aria-current={settings ? 'page' : undefined}>
                    <Icon shape="settings" />
                    Settings
                </Link>
            </nav>
            {children}
            <div className="utilities">
                <Link className="plain" href="/whats-new">
                    <Icon shape="news" />
                    What&apos;s new
                </Link>
                <button className="plain" onClick={() => router.post('/logout')}>
                    <Icon shape="signOut" />
                    Sign out
                </button>
            </div>
        </header>
    );
}
