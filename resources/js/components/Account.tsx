import { coinColour, coinTone } from '../colours';
import { date, pounds, when } from '../format';
import { ticker } from '../markets';
import Icon, { type Shape } from './Icon';
import Summary from './Summary';

interface Asset {
    code: string;
    name: string;
    amount: number;
    inOrders: number;
    locked: number;
    value: number | null;
    paid: number | null;
}

export interface OpenOrder {
    id: string;
    code: string;
    name: string;
    quote: string;
    side: string;
    kind: string;
    amount: number;
    filled: number;
    price: number | null;
    limit: number | null;
    /** What it could trade at now. */
    now: number | null;
    borrowed: boolean;
    placed: number;
    text: string;
}

/** What was behind a trade. Kraken doesn't say whether `outside` was by hand or another app. */
export type Origin = 'rule' | 'asked' | 'bot' | 'stop-loss' | 'take-profit' | 'liquidation' | 'outside';

export interface Fill {
    id: string;
    time: number;
    code: string;
    name: string;
    quote: string;
    side: string;
    amount: number;
    price: number;
    cost: number;
    fee: number;
    /** Null until Kraken has been asked. */
    origin: Origin | null;
}

export interface KrakenAccount {
    checked: number | null;
    stale: boolean;
    problem: string | null;
    total: number;
    cash: number;
    coins: number;
    assets: Asset[];
    orders: OpenOrder[];
    trades: Fill[];
}

const cash = ['GBP', 'USD', 'EUR'];
/** Trades listed before the rest are folded away. */
const NEWEST = 5;
const amount = (value: number) => value.toLocaleString('en-GB', { maximumFractionDigits: 8 });

/** Prices of small coins need more than two decimals. */
export function money(value: number, currency: string) {
    if (!cash.includes(currency)) {
        return `${amount(value)} ${currency}`.trim();
    }
    const small = value > 0 && value < 1 ? { maximumSignificantDigits: 4 } : {};
    return value.toLocaleString('en-GB', {
        style: 'currency',
        currency,
        currencyDisplay: 'narrowSymbol',
        ...small,
    });
}

/** What was paid or charged, in whole pennies unless it is less than one. */
const sum = (value: number, currency: string) =>
    value >= 0.01 && cash.includes(currency)
        ? value.toLocaleString('en-GB', {
              style: 'currency',
              currency,
              currencyDisplay: 'narrowSymbol',
          })
        : money(value, currency);

export function accountProblems(account: KrakenAccount | null) {
    if (!account?.problem && !account?.stale) {
        return [];
    }
    const last = account.checked
        ? ` These figures are from ${when(account.checked, { day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' })}.`
        : '';
    return [
        `Your Kraken account couldn't be updated.${last}${account.problem ? ` The reason: ${account.problem.replace(/\.$/, '')}.` : ''}`,
    ];
}

/** What a waiting order is waiting for, in as few words as will do. */
export function terms(order: OpenOrder): {
    icon: Shape;
    title: string;
    price: string | null;
    or?: string;
    more?: string;
} {
    const buying = order.side === 'buy';
    const what = `${buying ? 'Buy' : 'Sell'} ${order.name}`;
    const price = order.price === null ? null : money(order.price, order.quote);
    const limit = order.limit === null ? null : money(order.limit, order.quote);
    const [kind, limited] = order.kind.endsWith('-limit') ? [order.kind.slice(0, -6), true] : [order.kind, false];
    const rises = kind === 'stop-loss' ? buying : !buying;

    if (kind === 'limit' && price) {
        return {
            icon: rises ? 'up' : 'down',
            title: `${what} at`,
            price,
            or: buying ? 'or less' : 'or more',
        };
    }
    if (kind === 'market') {
        return { icon: 'clock', title: `${what} at the next price`, price: null };
    }
    if ((kind === 'stop-loss' || kind === 'take-profit') && price && (!limited || limit)) {
        return {
            icon: kind === 'stop-loss' ? 'shield' : rises ? 'up' : 'down',
            title: `${what} if it ${rises ? 'rises' : 'falls'} to`,
            price,
            ...(limited && { more: `for ${limit} or ${buying ? 'less' : 'more'}` }),
        };
    }
    return { icon: 'clock', title: what, price: null, more: `Kraken calls it "${order.text}"` };
}

const origins: Record<Origin, { icon: Shape; label: string }> = {
    rule: { icon: 'auto', label: 'Automatic: Breakwater' },
    bot: { icon: 'auto', label: 'Automatic: Kraken' },
    'stop-loss': { icon: 'auto', label: 'Automatic: stop-loss' },
    'take-profit': { icon: 'auto', label: 'Automatic: take-profit' },
    liquidation: { icon: 'auto', label: 'Automatic: closed by Kraken' },
    asked: { icon: 'talk', label: 'You asked Breakwater' },
    outside: { icon: 'person', label: 'Placed on Kraken' },
};

/** Whether a trade happened by itself, rather than a person choosing that moment. */
export const isAutomatic = ({ origin }: Pick<Fill, 'origin'>) => origin !== null && origins[origin].icon === 'auto';

/** Worth under a pound, with nothing riding on it. */
function isLeftover({ value, inOrders }: Asset) {
    return value !== null && value < 1 && inOrders === 0;
}

export default function Account({ account }: { account: KrakenAccount }) {
    const { assets, orders, trades } = account;
    const main = assets.filter((asset) => !isLeftover(asset));
    const leftovers = main.length ? assets.filter(isLeftover) : [];
    const foreign = trades.some((trade) => trade.quote !== 'GBP');

    return (
        <div className="ledger">
            <Balance account={account} />
            <section className="panel">
                <h2>
                    <Icon shape="real" />
                    What you own
                </h2>
                {assets.length ? (
                    <ul className="cards">
                        {(main.length ? main : assets).map((asset) => (
                            <Holding key={asset.code} asset={asset} foreign={foreign} />
                        ))}
                    </ul>
                ) : (
                    <p>This account is empty.</p>
                )}
                {leftovers.length > 0 && (
                    <details>
                        <Summary icon="coins">
                            {leftovers.length} small leftover{leftovers.length > 1 && 's'}, worth{' '}
                            {pounds(leftovers.reduce((sum, { value }) => sum + (value ?? 0), 0))}
                        </Summary>
                        <dl>
                            {leftovers.map(({ code, name, amount: held, value }) => (
                                <div key={code}>
                                    <dt>{cash.includes(code) ? name : `${amount(held)} ${ticker(code)}`}</dt>
                                    <dd>{value !== null && value < 0.01 ? 'Under 1p' : pounds(value ?? 0)}</dd>
                                </div>
                            ))}
                        </dl>
                    </details>
                )}
            </section>

            <section className="panel">
                <h2>
                    <Icon shape="waiting" />
                    Waiting orders
                </h2>
                {orders.length ? (
                    <ul className="cards">
                        {orders.map((order) => (
                            <Waiting key={order.id} order={order} />
                        ))}
                    </ul>
                ) : (
                    <p>None.</p>
                )}
            </section>

            <section className="panel">
                <h2>
                    <Icon shape="receipt" />
                    Latest trades
                </h2>
                {trades.length ? <Trades trades={trades.slice(0, NEWEST)} /> : <p>None yet.</p>}
                {trades.length > NEWEST && (
                    <details>
                        <Summary icon="history">Older trades</Summary>
                        <Trades trades={trades.slice(NEWEST)} />
                    </details>
                )}
            </section>
        </div>
    );
}

/** Any other coin shows its first letter. */
export const signs: Record<string, Shape> = {
    GBP: 'pounds',
    USD: 'dollars',
    EUR: 'euros',
    XBT: 'bitcoin',
    ETH: 'ethereum',
};

export function Coin({ code }: { code: string }) {
    return (
        <span className="badge" aria-hidden="true">
            {signs[code] ? <Icon shape={signs[code]} /> : ticker(code).slice(0, 1)}
        </span>
    );
}

function Balance({ account }: { account: KrakenAccount }) {
    const { assets, checked, total, cash, coins } = account;
    let share = 0;
    const slices = assets.flatMap(({ code, value }) => {
        if (!value || total <= 0) return [];
        const start = share;
        share += (100 * value) / total;
        return [`${coinColour(code)} ${start}% ${share}%`];
    });
    return (
        <section className="panel balance">
            <div>
                <h2>Total on Kraken</h2>
                <strong>{pounds(total)}</strong>
                {checked && <p className="note">Checked at {when(checked, { hour: '2-digit', minute: '2-digit' })}</p>}
            </div>
            {slices.length > 0 && (
                <span
                    className="allocation"
                    aria-hidden="true"
                    style={{ background: `conic-gradient(${slices.join(',')})` }}
                />
            )}
            <dl>
                <div>
                    <dt>Cash</dt>
                    <dd>{pounds(cash)}</dd>
                </div>
                <div>
                    <dt>In coins</dt>
                    <dd>{pounds(coins)}</dd>
                </div>
            </dl>
            {assets.some((asset) => asset.value === null) && (
                <p className="note">Assets without a price are left out.</p>
            )}
        </section>
    );
}

function Holding({ asset, foreign }: { asset: Asset; foreign: boolean }) {
    const { code, name, value, paid, inOrders, locked } = asset;
    const isCash = cash.includes(code);
    const show = (value: number) => (isCash ? money(value, code) : `${amount(value)} ${ticker(code)}`);
    const free = Math.max(0, asset.amount - inOrders - locked);

    return (
        <li className="card" style={coinTone(code)}>
            <Coin code={code} />
            <b>{name}</b>
            <b className="figure">{value === null ? 'No price' : pounds(value)}</b>
            {code !== 'GBP' && (
                <p className="sides">
                    <span>{show(asset.amount)}</span>
                    {paid !== null && (
                        <span>
                            {foreign ? 'Cost about' : 'Cost'} {pounds(paid)}
                        </span>
                    )}
                </p>
            )}
            {value === null && <p className="end">Not in your total</p>}
            {value !== null && paid !== null && <Gain made={value - paid} paid={paid} />}
            {(inOrders > 0 || locked > 0) && (
                <div className="tied">
                    {inOrders > 0 && (
                        <>
                            <div className="bar" aria-hidden="true">
                                <i
                                    style={{
                                        width: `${Math.min(100, (100 * inOrders) / asset.amount)}%`,
                                    }}
                                />
                            </div>
                            {free > 0 ? (
                                <p className="sides">
                                    <span>{show(inOrders)} in orders</span> <span>{show(free)} free</span>
                                </p>
                            ) : (
                                <p>{locked > 0 ? `${show(inOrders)} in orders` : 'All in orders'}</p>
                            )}
                        </>
                    )}
                    {locked > 0 && (
                        <p>
                            <Icon shape="locked" />
                            {show(locked)} staked or on hold
                        </p>
                    )}
                </div>
            )}
        </li>
    );
}

function Gain({ made, paid }: { made: number; paid: number }) {
    if (Math.abs(made) < 0.005) {
        return <p className="end">Level</p>;
    }
    const percent = paid > 0 ? ` (${((Math.abs(made) / paid) * 100).toFixed(1)}%)` : '';

    return (
        <p className={`end ${made > 0 ? 'rose' : 'fell'}`}>
            <Icon shape={made > 0 ? 'rising' : 'falling'} />
            {`${made > 0 ? 'Up' : 'Down'} ${pounds(Math.abs(made))}${percent}`}
        </p>
    );
}

function Waiting({ order }: { order: OpenOrder }) {
    const { icon, title, price, or, more } = terms(order);
    const coins = `${amount(order.amount)} ${ticker(order.code)}`;
    const away = order.price && order.now ? Math.abs(order.price / order.now - 1) * 100 : null;

    return (
        <li className="card" style={coinTone(order.code)}>
            <span className="badge" aria-hidden="true">
                <Icon shape={icon} />
            </span>
            <p className="terms">
                <span>{title}</span>
                <b className="figure">{price ?? coins}</b> {or}
            </p>
            {away !== null && <p className="end">{away.toFixed(1)}% away</p>}
            <p className="sides">
                {(order.filled > 0 || price) && (
                    <span>{order.filled > 0 ? `${amount(order.filled)} of ${coins} done` : coins}</span>
                )}
                {more && <span>{more}</span>}
            </p>
            <time className="end">{date(order.placed)}</time>
            {order.borrowed && (
                <p className="borrowed">
                    <Icon shape="warning" />
                    Uses borrowed money, so it can lose more than you put in.
                </p>
            )}
        </li>
    );
}

function Trades({ trades }: { trades: Fill[] }) {
    return (
        <ol className="cards">
            {trades.map(({ id, side, code, name, quote, time, ...trade }) => (
                <li key={id} className="card" style={coinTone(code)}>
                    <span className={side === 'buy' ? 'badge' : 'badge gone-out'} aria-hidden="true">
                        <Icon shape={side === 'buy' ? 'buy' : 'sell'} />
                    </span>
                    <b>
                        {side === 'buy' ? 'Bought' : 'Sold'} {name}
                    </b>
                    <b className="figure">{sum(trade.cost, quote)}</b>
                    <p className="sides">
                        {amount(trade.amount)} {ticker(code)} at {money(trade.price, quote)}
                    </p>
                    <p className="end">{sum(trade.fee, quote)} fee</p>
                    <time>{date(time)}</time>
                    {trade.origin && (
                        <p className={isAutomatic(trade) ? 'origin automatic' : 'origin'}>
                            <Icon shape={origins[trade.origin].icon} />
                            {origins[trade.origin].label}
                        </p>
                    )}
                </li>
            ))}
        </ol>
    );
}
