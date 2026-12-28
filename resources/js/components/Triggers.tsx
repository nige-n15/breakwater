import type { ReactNode } from 'react';

import { describe, type Signals, type Trigger } from '../trading';
import Icon, { type Shape } from './Icon';

/** When a strategy buys and sells, as small pictures of what the price does. */
export default function Triggers({ signals }: { signals: Signals }) {
    const { buys, buysWhen, sells, sellsWhen } = describe(signals);

    return (
        <div className="triggers">
            <Side icon="buy" title={buysWhen} triggers={buys}>
                <li>
                    <Icon shape="waiting" />
                    Waits {signals.wait_hours} {signals.wait_hours === 1 ? 'hour' : 'hours'} between trades
                </li>
                {signals.second_look && (
                    <li>
                        <Icon shape="robot" />
                        The assistant can hold back a buy
                    </li>
                )}
            </Side>
            <Side icon="sell" title={sellsWhen} triggers={sells} />
        </div>
    );
}

function Side({
    icon,
    title,
    triggers,
    children,
}: {
    icon: Shape;
    title: string;
    triggers: Trigger[];
    children?: ReactNode;
}) {
    return (
        <section>
            <h3>
                <Icon shape={icon} />
                {title}
            </h3>
            <ul className="scenes">
                {triggers.map(({ key, name, level, value, about }) => (
                    <li key={key}>
                        <Scene of={key} level={level} />
                        <p>{name}</p>
                        <p>
                            <b>{value}</b> <span className="note">{about}</span>
                        </p>
                    </li>
                ))}
            </ul>
            {children && <ul className="always">{children}</ul>}
        </section>
    );
}

interface Drawing {
    /** What the price is measured against, dashed. */
    mark: string;
    price: string;
    /** Where it buys or sells. */
    at: [x: number, y: number];
    good: boolean;
}

/** Not to scale. They show the idea, and the words beside them give the level. */
const drawings: Record<Exclude<Trigger['key'], 'greed'>, Drawing> = {
    above_average: { mark: 'M2 27 94 19', price: 'M2 35 16 30 28 33 46 21 60 24 88 7', at: [88, 7], good: true },
    dip: { mark: 'M2 6H94', price: 'M2 26 16 16 32 6 48 15 60 12 84 31', at: [84, 31], good: true },
    calm: { mark: 'M2 9H94M2 31H94', price: 'M2 21 14 17 26 23 40 18 54 22 68 17 88 20', at: [88, 20], good: true },
    stop_loss: { mark: 'M2 12H94', price: 'M2 12 18 7 34 15 48 12 64 23 84 33', at: [84, 33], good: false },
    take_profit: { mark: 'M2 32H94', price: 'M2 32 18 25 32 28 50 16 62 19 86 6', at: [86, 6], good: true },
    trail: { mark: 'M44 6H94', price: 'M2 34 16 24 28 27 46 6 62 13 72 11 86 23', at: [86, 23], good: false },
    below_average: { mark: 'M2 14 94 20', price: 'M2 5 16 9 28 6 46 17 60 16 86 34', at: [86, 34], good: false },
};

function Scene({ of, level }: { of: Trigger['key']; level: number }) {
    if (of === 'greed') {
        // A dial from 0 to 100, filled up to the most it allows.
        const turn = Math.PI * (1 - level / 100);
        return (
            <svg className="scene" viewBox="0 0 96 40" aria-hidden="true">
                <path className="mark whole" d="M18 36A30 30 0 0 1 78 36" />
                <path
                    className="price"
                    d="M18 36A30 30 0 0 1 78 36"
                    pathLength={100}
                    strokeDasharray={`${level} 100`}
                />
                <circle className="good" cx={48 + 30 * Math.cos(turn)} cy={36 - 30 * Math.sin(turn)} r={4} />
            </svg>
        );
    }
    const { mark, price, at, good } = drawings[of];

    return (
        <svg className="scene" viewBox="0 0 96 40" aria-hidden="true">
            <path className="mark" d={mark} />
            <path className="price" d={price} />
            <circle className={good ? 'good' : 'bad'} cx={at[0]} cy={at[1]} r={4} />
        </svg>
    );
}
