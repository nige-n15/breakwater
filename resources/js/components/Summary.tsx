import type { ReactNode } from 'react';

import Icon, { type Shape } from './Icon';

/** The part of a folded section that can be pressed. The arrow turns over when it opens. */
export default function Summary({ icon, children }: { icon: Shape; children: ReactNode }) {
    return (
        <summary>
            <Icon shape={icon} />
            <span>{children}</span>
            <Icon shape="open" />
        </summary>
    );
}
