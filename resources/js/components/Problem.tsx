import type { ReactNode } from 'react';

import Icon from './Icon';

/** Something the person needs to know before anything else. */
export default function Problem({ alert = true, children }: { alert?: boolean; children: ReactNode }) {
    return (
        <p role={alert ? 'alert' : undefined} className="problem">
            <Icon shape="problem" />
            <span>{children}</span>
        </p>
    );
}

/** A smaller one, inside a panel on the desk. */
export function Hitch({ role, children }: { role?: 'alert' | 'status'; children: ReactNode }) {
    return (
        <p role={role} className="hitch">
            <Icon shape="warning" />
            <span>{children}</span>
        </p>
    );
}
