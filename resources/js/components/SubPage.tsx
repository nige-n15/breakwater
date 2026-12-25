import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { palette, type Colours } from '../colours';
import Brand from './Brand';
import Icon, { type Shape } from './Icon';

export default function SubPage({
    colours,
    icon,
    title,
    tabs,
    children,
}: {
    colours: Colours | null;
    icon: Shape;
    title: string;
    tabs?: ReactNode;
    children: ReactNode;
}) {
    return (
        <div className="page" style={palette(colours)}>
            <header className="top">
                <Brand />
                <h1>
                    <Icon shape={icon} />
                    {title}
                </h1>
                {tabs}
                <Link className="plain" href="/">
                    <Icon shape="back" />
                    Back
                </Link>
            </header>
            <main className="sheet">{children}</main>
        </div>
    );
}
