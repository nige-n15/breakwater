import { Link, router } from '@inertiajs/react';

import { useAction } from '../action';
import { when } from '../format';
import { tradingPage } from '../trading';
import CheckKraken from './CheckKraken';
import Icon from './Icon';
import Problem from './Problem';

export interface AutomaticTrading {
    on: boolean;
    /** How many live bots are on. */
    count: number;
    lostOut: boolean;
    halted: string | null;
    problem: string | null;
    /** Its orders that nobody has said they checked on Kraken. */
    unchecked: { id: number; time: number; side: string; name: string; amount: string }[];
    /** Riskier settings that start later. */
    waiting: { bot: number; name: string; at: number }[];
}

/** What needs a person's attention after automatic trading used real money. */
export default function AutomaticProblems({
    automatic: { lostOut, halted, problem, unchecked, waiting },
    canChange,
}: {
    automatic: AutomaticTrading;
    canChange: boolean;
}) {
    return (
        <>
            {(halted || unchecked.length > 0) && (
                <CheckKraken canChange={canChange}>
                    <p>
                        {halted
                            ? `Automatic trading has halted. ${halted}. Check your orders on Kraken now.`
                            : 'CHECK THIS YOURSELF ON KRAKEN NOW. Breakwater traded real money by itself, and it can get it wrong.'}
                    </p>
                    <ul>
                        {unchecked.map(({ id, time, side, name, amount }) => (
                            <li key={id}>
                                {side === 'buy' ? 'Bought' : 'Sold'} {amount} of {name},{' '}
                                {when(time, { weekday: 'long', hour: '2-digit', minute: '2-digit' })}
                            </li>
                        ))}
                    </ul>
                </CheckKraken>
            )}
            {lostOut && <Problem alert={false}>Automatic trading reached a loss limit, so it stopped buying.</Problem>}
            {!halted && problem && (
                <Problem alert={false}>The last automatic check didn&apos;t finish. {problem}</Problem>
            )}
            {waiting.map((one) => (
                <Waiting key={one.bot} {...one} canChange={canChange} />
            ))}
        </>
    );
}

/** Someone asked for these, perhaps without a new code. Whoever sees them here can still stop them. */
function Waiting({ bot, name, at, canChange }: AutomaticTrading['waiting'][number] & { canChange: boolean }) {
    const { busy, problem, options } = useAction();

    return (
        <div className="waiting">
            <p>
                <Icon shape="waiting" />
                Riskier settings for “{name}” start {when(at, { weekday: 'long', hour: '2-digit', minute: '2-digit' })}.
                {canChange && " Cancel them if you didn't ask for this."}
            </p>
            {problem && <Problem>{problem}</Problem>}
            <div className="actions">
                {canChange && (
                    <button
                        type="button"
                        className="quiet"
                        disabled={busy}
                        onClick={() =>
                            router.delete(`/settings/trading/waiting${bot === 1 ? '' : `?bot=${bot}`}`, options)
                        }
                    >
                        <Icon shape="undo" />
                        Cancel these
                    </button>
                )}
                <Link href={tradingPage(bot)}>See what changes</Link>
            </div>
        </div>
    );
}
