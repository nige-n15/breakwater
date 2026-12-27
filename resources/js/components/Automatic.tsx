import { when } from '../format';
import CheckKraken from './CheckKraken';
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
}

/** What needs a person's attention after automatic trading used real money. */
export default function AutomaticProblems({
    automatic: { lostOut, halted, problem, unchecked },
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
        </>
    );
}
