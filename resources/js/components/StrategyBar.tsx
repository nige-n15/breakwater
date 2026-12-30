import { Link, router } from '@inertiajs/react';
import { useState } from 'react';

import { useAction } from '../action';
import { follows, type Rules, type Strategy } from '../trading';
import Icon from './Icon';
import Problem from './Problem';
import Summary from './Summary';

/** Which strategy the form follows. Choosing one only fills it in. The one in use is changed by saving the form. */
export default function StrategyBar({
    strategies,
    chosen,
    using,
    rules,
    canChange,
    shared,
    onChoose,
    onSaved,
}: {
    strategies: Strategy[];
    chosen: number | null;
    /** The one automatic trading follows. */
    using: number | null;
    /** What is in the form. Null while something typed is missing or out of range. */
    rules: Rules | null;
    canChange: boolean;
    /** Whether another live bot follows the chosen one, so saving it here would change that bot too. */
    shared: boolean;
    onChoose: (strategy: Strategy) => void;
    onSaved: (id: number) => void;
}) {
    const { busy, problem, options } = useAction();
    const [name, setName] = useState('');
    const [open, setOpen] = useState(false);
    const current = strategies.find(({ id }) => id === chosen);
    const differs = !current || (rules !== null && !follows(rules, current));

    return (
        <section className="bare status" aria-label="Strategy">
            {problem && <Problem>Not saved. {problem}</Problem>}
            <label className="state" htmlFor="strategy">
                <Icon shape="decide" />
                Strategy
            </label>
            <select
                id="strategy"
                disabled={!canChange || busy}
                value={chosen ?? ''}
                onChange={(event) => {
                    const one = strategies.find(({ id }) => id === Number(event.target.value));
                    if (one) {
                        onChoose(one);
                    }
                }}
            >
                {!current && <option value="">None</option>}
                {strategies.map(({ id, name }) => (
                    <option key={id} value={id}>
                        {name}
                    </option>
                ))}
            </select>
            {current && chosen !== using && (
                <p className="note">Automatic trading doesn&apos;t use this one until you save the settings.</p>
            )}
            {canChange && differs && (
                <>
                    {current && chosen !== using && !shared && (
                        <button
                            type="button"
                            className="quiet"
                            disabled={busy || !rules}
                            onClick={() =>
                                router.put(
                                    `/settings/strategies/${current.id}`,
                                    { rules: { ...rules! } },
                                    { ...options, preserveState: true },
                                )
                            }
                        >
                            <Icon shape="save" />
                            Save only the strategy
                        </button>
                    )}
                    <details className="drop" open={open} onToggle={(event) => setOpen(event.currentTarget.open)}>
                        <Summary icon="copy">Save as a new one</Summary>
                        <form
                            onSubmit={(event) => {
                                event.preventDefault();
                                router.post(
                                    '/settings/strategies',
                                    { name, rules: { ...rules! } },
                                    {
                                        ...options,
                                        preserveState: true,
                                        onSuccess: (page) => {
                                            const all = page.props.strategies as Strategy[];
                                            const made = all.find((one) => one.name === name.trim());
                                            if (made) {
                                                onSaved(made.id);
                                            }
                                            setName('');
                                            setOpen(false);
                                        },
                                    },
                                );
                            }}
                        >
                            <label>
                                Its name
                                <input
                                    type="text"
                                    required
                                    maxLength={40}
                                    value={name}
                                    onChange={(event) => setName(event.target.value)}
                                />
                            </label>
                            <p>It keeps when to buy and sell, not your coins or amounts.</p>
                            <button className="button" disabled={busy || !rules}>
                                <Icon shape="save" />
                                {busy ? 'Saving…' : 'Save strategy'}
                            </button>
                        </form>
                    </details>
                </>
            )}
            <Link className="plain help-choosing" href="/settings/strategies">
                See and compare them
            </Link>
        </section>
    );
}
