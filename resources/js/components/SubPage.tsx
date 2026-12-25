import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { palette, type Colours } from '../colours';
import Brand from './Brand';
import Edition from './Edition';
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
            <div className="deep">
                <header className="wide top">
                    <Brand />
                    <Edition />
                    <Link className="plain back" href="/">
                        <Icon shape="back" />
                        Back
                    </Link>
                </header>
                <div className="wide intro">
                    <h1>
                        <Icon shape={icon} />
                        {title}
                    </h1>
                    {tabs}
                </div>
            </div>
            <main className="wide appearance">{children}</main>
        </div>
    );
}
