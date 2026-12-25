import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { palette, type Colours } from '../colours';
import Edition from './Edition';

export default function SubPage({
    colours,
    title,
    tabs,
    children,
}: {
    colours: Colours | null;
    title: string;
    tabs?: ReactNode;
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
                    <h1>{title}</h1>
                    {tabs}
                </div>
            </div>
            <main className="wide appearance">{children}</main>
        </div>
    );
}
