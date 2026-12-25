import { when } from '../format';
import { type MarketData, price } from '../markets';
import Icon from './Icon';

/** Market trades listed. */
const TAPE = 6;

export default function Tape({ market, currency }: { market: MarketData; currency: string }) {
    return (
        <section className="panel tape" aria-labelledby="tape">
            <h2 id="tape">
                <Icon shape="swap" />
                Market trades
            </h2>
            <table>
                <thead>
                    <tr>
                        <th>Time</th>
                        <th>Price</th>
                        <th>Amount</th>
                        <th>Type</th>
                    </tr>
                </thead>
                <tbody>
                    {market.trades.slice(0, TAPE).map((trade, i) => (
                        <tr key={`${trade.time}-${i}`}>
                            <td>{when(trade.time, { hour: '2-digit', minute: '2-digit', second: '2-digit' })}</td>
                            <td>{price(trade.price, currency, market.decimals)}</td>
                            <td>{trade.amount.toLocaleString('en-GB', { maximumSignificantDigits: 4 })}</td>
                            <td className={trade.side === 'buy' ? 'rose' : 'fell'}>
                                <Icon shape={trade.side === 'buy' ? 'buy' : 'sell'} />
                                {trade.side === 'buy' ? 'Buy' : 'Sale'}
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </section>
    );
}
