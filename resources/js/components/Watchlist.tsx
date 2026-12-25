import { useEffect, useRef, useState } from 'react';

import { coinTone } from '../colours';
import { currencyName, price, type Quote, ticker, useSave } from '../markets';
import { Coin, signs } from './Account';
import { explain } from './Ask';
import type { Watch } from './Desk';
import Icon from './Icon';
import Problem, { Hitch } from './Problem';

const MOST = 12;
/** Kraken has hundreds. Anything further down is found by typing. */
const LISTED = 60;

interface Option {
    code: string;
    name: string;
}

export default function Watchlist({
    watch,
    quotes,
    problem,
    chosen,
    canChange,
    onChoose,
}: {
    watch: Watch;
    quotes: Quote[] | null;
    problem: string | null;
    chosen: string;
    canChange: boolean;
    onChoose: (code: string) => void;
}) {
    const [choosing, setChoosing] = useState(false);
    const [unsaved, save] = useSave('/watchlist');
    const { currency, currencies, coins } = watch;

    return (
        <section className="panel markets" aria-label="Markets">
            <header>
                <h2>
                    <Icon shape="watch" />
                    Markets
                </h2>
                {canChange && (
                    <button className="plain" onClick={() => setChoosing(true)}>
                        <Icon shape="choose" />
                        Choose markets
                    </button>
                )}
            </header>
            {canChange ? (
                <div className="switch" role="group" aria-label="Currency to trade in">
                    {currencies.map((one) => (
                        <button
                            key={one}
                            aria-pressed={one === currency}
                            onClick={() => save({ currency: one, coins })}
                        >
                            <span className="sr-only">Prices in {currencyName(one)}</span>
                            {signs[one] && <Icon shape={signs[one]} />}
                            <span aria-hidden="true">{one}</span>
                        </button>
                    ))}
                </div>
            ) : (
                <p className="note">Prices in {currencyName(currency)}</p>
            )}
            {unsaved && <Hitch role="alert">{unsaved}</Hitch>}
            {problem && <Hitch role="status">{problem}</Hitch>}
            {!quotes && !problem && <p className="note">Getting prices…</p>}
            <ul className="quotes">
                {quotes?.map((quote) => (
                    <li key={quote.code}>
                        <button aria-pressed={quote.code === chosen} onClick={() => onChoose(quote.code)}>
                            <Row quote={quote} currency={currency} />
                        </button>
                    </li>
                ))}
            </ul>
            {choosing && (
                <Picker
                    currency={currency}
                    coins={coins}
                    quotes={quotes ?? []}
                    done={(coins) => {
                        setChoosing(false);
                        if (coins) {
                            save({ currency, coins });
                        }
                    }}
                />
            )}
        </section>
    );
}

export function Row({ quote, currency }: { quote: Quote; currency: string }) {
    const { name, code, available, high, low, change, decimals } = quote;
    const label = (
        <span className="coin" style={coinTone(code)}>
            <Coin code={code} />
            <span className="name">
                <b>{name}</b>
                {name !== ticker(code) && <small>{ticker(code)}</small>}
            </span>
        </span>
    );
    if (!available || quote.price === null) {
        return (
            <>
                {label}
                <span className="gone">
                    {available ? 'No price just now' : `Kraken doesn't sell it for ${currencyName(currency)}`}
                </span>
            </>
        );
    }
    const show = (value: number) => price(value, currency, decimals);

    return (
        <>
            {label}
            <span className="now">
                <b>{show(quote.price)}</b>
                {change !== null && <Move change={change} />}
            </span>
            {high !== null && low !== null && (
                <>
                    <Track price={quote.price} low={low} high={high} />
                    <span className="sr-only">
                        Lowest today {show(low)}, highest today {show(high)}
                    </span>
                </>
            )}
        </>
    );
}

/** The same place, drawn as a mark on a line. */
export function Track({ price, low, high }: { price: number; low: number; high: number }) {
    return (
        <span className="track" aria-hidden="true">
            <i style={{ left: `${place(price, low, high)}%` }} />
        </span>
    );
}

/** Where a price sits between the day's low and high, from 0 to 100. */
export function place(price: number, low: number, high: number) {
    return high > low ? Math.min(100, Math.max(0, ((price - low) / (high - low)) * 100)) : 50;
}

/** An arrow as well as a colour, for anyone who can't tell the colours apart. */
export function Move({ change }: { change: number }) {
    const size = Math.abs(change).toFixed(1);
    if (size === '0.0') {
        return <span className="move">Level today</span>;
    }
    return (
        <span className={`move ${change > 0 ? 'rose' : 'fell'}`}>
            <Icon shape={change > 0 ? 'rising' : 'falling'} />
            <span className="sr-only">{change > 0 ? 'Up ' : 'Down '}</span>
            {size}%<span className="today"> today</span>
        </span>
    );
}

/** Every word must appear in the name or in either code. */
export function find(markets: Option[], text: string) {
    const words = text.toLowerCase().split(/\s+/).filter(Boolean);
    return markets.filter(({ code, name }) => {
        const all = `${name} ${code} ${ticker(code)}`.toLowerCase();
        return words.every((word) => all.includes(word));
    });
}

function Picker({
    currency,
    coins,
    quotes,
    done,
}: {
    currency: string;
    coins: string[];
    quotes: Quote[];
    done: (coins?: string[]) => void;
}) {
    const dialog = useRef<HTMLDialogElement>(null);
    const [markets, setMarkets] = useState<Option[] | null>(null);
    const [problem, setProblem] = useState<string | null>(null);
    const [picked, setPicked] = useState(coins);
    const [text, setText] = useState('');

    useEffect(() => {
        dialog.current?.showModal();
        const stop = new AbortController();
        const load = async () => {
            try {
                const response = await fetch('/markets', {
                    headers: { Accept: 'application/json' },
                    signal: stop.signal,
                });
                const body = await response.text();
                if (response.ok) {
                    setMarkets((JSON.parse(body) as { markets: Option[] }).markets);
                } else {
                    setProblem(explain(response.status, body));
                }
            } catch {
                if (!stop.signal.aborted) {
                    setProblem("The list couldn't be fetched. Close this and try again.");
                }
            }
        };
        void load();

        return () => stop.abort();
    }, []);

    const known = new Set(markets?.map((market) => market.code));
    // Coins without a market in this currency stay on the list until someone takes them off.
    const others = quotes.filter((quote) => coins.includes(quote.code) && !known.has(quote.code));
    const first = (one: Option) => (coins.includes(one.code) ? 0 : 1);
    const all = markets ? [...markets, ...others].sort((a, b) => first(a) - first(b)) : [];
    const found = find(all, text);
    const full = picked.length >= MOST;

    return (
        <dialog ref={dialog} className="picker" aria-labelledby="picker-title" onClose={() => done()}>
            <h2 id="picker-title">
                <Icon shape="choose" />
                Choose markets
            </h2>
            <p>
                Pick up to {MOST}. These are sold for {currencyName(currency)}, most traded first.
            </p>
            <label htmlFor="picker-search">
                <Icon shape="search" />
                Search by name
            </label>
            <input
                id="picker-search"
                type="search"
                autoComplete="off"
                value={text}
                onChange={(event) => setText(event.target.value)}
            />
            {problem && <Problem>{problem}</Problem>}
            {!markets && !problem && <p className="note">Getting the list…</p>}
            <ul>
                {found.slice(0, LISTED).map(({ code, name }) => {
                    const on = picked.includes(code);
                    return (
                        <li key={code}>
                            <label>
                                <input
                                    type="checkbox"
                                    checked={on}
                                    disabled={!on && full}
                                    onChange={() =>
                                        setPicked(on ? picked.filter((one) => one !== code) : [...picked, code])
                                    }
                                />
                                <span>{name}</span>
                                {name !== ticker(code) && <small>{ticker(code)}</small>}
                                {!known.has(code) && <small>not sold for {currencyName(currency)}</small>}
                            </label>
                        </li>
                    );
                })}
            </ul>
            {markets && !found.length && <p>Nothing matches. Check the spelling, or try another currency.</p>}
            {found.length > LISTED && <p className="note">Type a name to find more.</p>}
            <footer>
                <p role="status">
                    {picked.length} of {MOST} chosen
                    {full && '. Take one off to add another'}
                </p>
                <button className="plain" onClick={() => done()}>
                    <Icon shape="no" />
                    Cancel
                </button>
                <button className="button" disabled={!picked.length || !markets} onClick={() => done(picked)}>
                    <Icon shape="yes" />
                    Save
                </button>
            </footer>
        </dialog>
    );
}
