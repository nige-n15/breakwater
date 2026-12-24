import { date, pounds, when } from '../format';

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
    name: string;
    quote: string;
    side: string;
    kind: string;
    amount: number;
    filled: number;
    price: number | null;
    limit: number | null;
    borrowed: boolean;
    placed: number;
    text: string;
}

interface Fill {
    id: string;
    time: number;
    name: string;
    quote: string;
    side: string;
    amount: number;
    price: number;
    cost: number;
    fee: number;
}

export interface KrakenAccount {
    checked: number | null;
    stale: boolean;
    problem: string | null;
    total: number;
    assets: Asset[];
    orders: OpenOrder[];
    trades: Fill[];
}

const cash = ['GBP', 'USD', 'EUR'];
const amount = (value: number) => value.toLocaleString('en-GB', { maximumFractionDigits: 8 });

/** Prices of small coins need more than two decimals. */
export function money(value: number, currency: string) {
    if (!cash.includes(currency)) {
        return `${amount(value)} ${currency}`.trim();
    }
    const small = value > 0 && value < 1 ? { maximumSignificantDigits: 4 } : {};
    return value.toLocaleString('en-GB', { style: 'currency', currency, ...small });
}

export function accountProblems(account: KrakenAccount | null) {
    if (!account?.problem && !account?.stale) {
        return [];
    }
    const last = account.checked
        ? ` These figures are from ${when(account.checked, { day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' })}.`
        : '';
    return [
        `Your Kraken account couldn't be updated.${last}${account.problem ? ` The reason: ${account.problem}.` : ''}`,
    ];
}

export function describe(order: OpenOrder) {
    const buying = order.side === 'buy';
    const what = `${buying ? 'Buy' : 'Sell'} ${amount(order.amount)} ${order.name}`;
    const price = order.price === null ? null : money(order.price, order.quote);
    const limit = order.limit === null ? null : money(order.limit, order.quote);
    const [kind, limited] = order.kind.endsWith('-limit') ? [order.kind.slice(0, -6), true] : [order.kind, false];
    const rises = kind === 'stop-loss' ? buying : !buying;

    if (kind === 'limit' && price) {
        return `${what} at ${price} or ${buying ? 'less' : 'more'}.`;
    }
    if (kind === 'market') {
        return `${what} at the next price.`;
    }
    if ((kind === 'stop-loss' || kind === 'take-profit') && price && (!limited || limit)) {
        const worst = limited ? `, for ${limit} or ${buying ? 'less' : 'more'}` : '';
        return `${what} if the price ${rises ? 'rises' : 'falls'} to ${price}${worst}.`;
    }
    return `${what}. Kraken describes it as "${order.text}".`;
}

export default function Account({ account }: { account: KrakenAccount }) {
    return (
        <section className="wrap kraken">
            <h2>What you have on Kraken</h2>
            {account.assets.length ? (
                <ul className="holdings">
                    {account.assets.map((asset) => (
                        <Holding key={asset.code} asset={asset} />
                    ))}
                </ul>
            ) : (
                <p>This account is empty.</p>
            )}
            {account.assets.some((asset) => asset.value === null) && (
                <p className="note">The total leaves out anything whose value isn&apos;t known.</p>
            )}

            <h2>Orders waiting</h2>
            {account.orders.length ? (
                <ul className="holdings">
                    {account.orders.map((order) => (
                        <li key={order.id}>
                            <b>{describe(order)}</b>
                            <p className="note">
                                Placed on {date(order.placed)}.
                                {order.filled > 0 && ` ${amount(order.filled)} done so far.`}
                                {order.borrowed && ' It uses borrowed money, so it can lose more than you put in.'}
                            </p>
                        </li>
                    ))}
                </ul>
            ) : (
                <p>Nothing is waiting to buy or sell.</p>
            )}

            <div className="story">
                <h2>Latest trades</h2>
                {account.trades.length ? (
                    <ol>
                        {account.trades.map((trade) => (
                            <li key={trade.id}>
                                <time>{date(trade.time)}</time>
                                <span>
                                    {`${trade.side === 'buy' ? 'Bought' : 'Sold'} ${amount(trade.amount)} ${trade.name} for ${money(trade.cost, trade.quote)}, at ${money(trade.price, trade.quote)} each. The fee was ${money(trade.fee, trade.quote)}.`}
                                </span>
                            </li>
                        ))}
                    </ol>
                ) : (
                    <p>No trades yet.</p>
                )}
            </div>
        </section>
    );
}

function Holding({ asset }: { asset: Asset }) {
    const isCash = cash.includes(asset.code);
    const show = (value: number) => (isCash ? money(value, asset.code) : amount(value));
    const change = asset.value === null || asset.paid === null ? null : asset.value - asset.paid;

    return (
        <li>
            <p className="holding">
                <span>{asset.name}</span>
                <span>{asset.value === null ? 'Value not known' : pounds(asset.value)}</span>
            </p>
            <p className="note">
                {asset.code !== 'GBP' && `You hold ${show(asset.amount)}${isCash ? '' : ` ${asset.name}`}. `}
                {!isCash && asset.paid === null && "What you paid isn't known. "}
                {asset.inOrders > 0 && `Of that, ${show(asset.inOrders)} is tied up in waiting orders. `}
                {asset.locked > 0 &&
                    `Of that, ${show(asset.locked)} is staked, earning rewards or on hold, so you may not be able to use it straight away.`}
            </p>
            {change !== null && asset.paid !== null && (
                <p className={`change ${change >= 0.005 ? 'up' : change <= -0.005 ? 'down' : ''}`}>
                    {Math.abs(change) < 0.005
                        ? `Level with the ${pounds(asset.paid)} you paid`
                        : `${change > 0 ? 'Up' : 'Down'} ${pounds(Math.abs(change))} on the ${pounds(asset.paid)} you paid`}
                </p>
            )}
        </li>
    );
}
