import type { ReactNode } from 'react';

import Icon, { type Shape } from './Icon';

export interface Fact {
    icon: Shape;
    name: string;
    value: ReactNode;
}

/** Short figures side by side, each with its name. */
export default function Facts({ facts }: { facts: Fact[] }) {
    return (
        <dl className="facts">
            {facts.map(({ icon, name, value }) => (
                <div key={name}>
                    <dt>
                        <Icon shape={icon} />
                        {name}
                    </dt>
                    <dd>{value}</dd>
                </div>
            ))}
        </dl>
    );
}
