import { coinTone } from '../colours';
import { date, when } from '../format';
import { Coin } from './Account';
import Icon from './Icon';

export interface Trade {
    id: number;
    time: number;
    side: string;
    coin: string;
    name: string;
    /** Null until Kraken has said what happened. */
    amount: string | null;
    why: string;
    note?: string | null;
}

export default function Trades({ trades }: { trades: Trade[] }) {
    return (
        <ul className="cards trades">
            {trades.map(({ id, time, side, coin, name, amount, why, note }) => (
                <li key={id} className="card" style={coinTone(coin)}>
                    <Coin code={coin} />
                    <b>
                        {amount
                            ? `${side === 'buy' ? 'Bought' : 'Sold'} ${amount} of ${name}`
                            : `${side === 'buy' ? 'Buying' : 'Selling'} ${name}. Waiting for Kraken`}
                    </b>
                    <time className="end">
                        {date(time)}, {when(time, { hour: '2-digit', minute: '2-digit' })}
                    </time>
                    <p>{why}</p>
                    {note && (
                        <p className="note">
                            <Icon shape="robot" />
                            {note}
                        </p>
                    )}
                </li>
            ))}
        </ul>
    );
}
