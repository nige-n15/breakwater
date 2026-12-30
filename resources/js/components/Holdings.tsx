import { coinTone } from '../colours';
import { date, pounds } from '../format';
import { Coin } from './Account';
import Facts, { type Fact } from './Facts';
import Icon from './Icon';
import { Hitch } from './Problem';

/** Coins a bot bought and hasn't sold. As in src/trading/holdings.rs. */
export interface Holding {
    code: string;
    name: string;
    /** How many of the coin, in words. */
    units: string;
    since: number;
    boughtAt: string;
    /** Pounds, with the fee for buying. */
    paid: number;
    /** Pounds it would fetch now, before the fee for selling. Null when Kraken can't be asked. */
    worth: number | null;
}

/** What waits on Kraken for one coin. As in src/trading/guards.rs. */
export interface Guard {
    code: string;
    name: string;
    /** Null when only this website's own checks protect the coins. */
    stop: string | null;
    take: string | null;
    /** Someone cancelled it on Kraken, so it isn't put back. */
    cancelled: boolean;
    /** The coins are the person's now, and it is still being cancelled. */
    leaving: boolean;
}

/** Pounds up or down, in words as well as colour. */
export function UpOrDown({ change }: { change: number }) {
    const pennies = Math.round(change * 100) / 100;
    if (pennies === 0) {
        return 'Level';
    }

    return (
        <span className={pennies > 0 ? 'rose' : 'fell'}>
            {pennies > 0 ? 'Up' : 'Down'} {pounds(Math.abs(pennies))}
        </span>
    );
}

/** What the open trades have gained or lost so far. Null when any of them has no price now. */
export const soFar = (holding: Holding[]) =>
    holding.reduce<number | null>(
        (sum, { paid, worth }) => (sum === null || worth === null ? null : sum + worth - paid),
        0,
    );

/** What a bot has now, with what would sell it. Leave `guards` out for practice money, which has none on Kraken. */
export default function Holdings({ holding, guards }: { holding: Holding[]; guards?: Guard[] | null }) {
    const leaving = guards?.filter((one) => one.leaving) ?? [];

    return (
        <section>
            <h3>
                <Icon shape="pot" />
                Holding now
            </h3>
            {guards === null && (
                <Hitch>Its stop-losses can&apos;t be shown just now. Look on Kraken if you need to know.</Hitch>
            )}
            {holding.length === 0 ? (
                <p className="note">Nothing.</p>
            ) : (
                <>
                    <ul className="cards trades">
                        {holding.map((one) => (
                            <Held
                                key={one.code}
                                one={one}
                                guard={guards?.find(({ code, leaving }) => code === one.code && !leaving)}
                                known={!!guards}
                            />
                        ))}
                    </ul>
                    <p className="note">The fee for buying is counted. The fee for selling is not.</p>
                </>
            )}
            {leaving.map(({ code, name, stop }) => (
                <Hitch key={code}>
                    The stop-loss for your {name} is still being cancelled on Kraken. Until then it sells at {stop}.
                </Hitch>
            ))}
        </section>
    );
}

function Held({
    one: { code, name, units, since, boughtAt, paid, worth },
    guard,
    known,
}: {
    one: Holding;
    guard?: Guard;
    /** Whether what waits on Kraken is known. */
    known: boolean;
}) {
    const facts: Fact[] = [
        { icon: 'buy', name: 'Paid', value: pounds(paid) },
        { icon: 'pounds', name: 'Worth now', value: worth === null ? 'Not known' : pounds(worth) },
        { icon: 'tag', name: 'Bought at', value: boughtAt },
        ...(known
            ? ([
                  { icon: 'shield', name: 'Stop-loss on Kraken', value: guard?.stop ?? 'None' },
                  { icon: 'rising', name: 'Take-profit on Kraken', value: guard?.take ?? 'None' },
              ] satisfies Fact[])
            : []),
    ];

    return (
        <li className="card" style={coinTone(code)}>
            <Coin code={code} />
            <b>
                {units} {name}
            </b>
            <time className="end">Since {date(since)}</time>
            {worth !== null && (
                <p>
                    <b>
                        <UpOrDown change={worth - paid} />
                    </b>{' '}
                    so far
                </p>
            )}
            <Facts facts={facts} />
            {known && !guard?.stop && (
                <Hitch>
                    {guard?.cancelled
                        ? `Someone cancelled the stop-loss for ${name} on Kraken. Only this website's checks protect it now, every five minutes.`
                        : `No stop-loss is waiting on Kraken for ${name} yet. This website checks it every five minutes.`}
                </Hitch>
            )}
        </li>
    );
}
