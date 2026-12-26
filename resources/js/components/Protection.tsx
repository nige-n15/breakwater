import Icon from './Icon';

/** What one buy could lose or make, in words from the server. Fees are included. */
export interface Plan {
    code: string;
    name: string;
    /** What it spends, and the price now. */
    amount: string;
    price: string;
    loss: { at: string; amount: string };
    /** Null when nothing says when to take a gain. */
    profit: { at: string; amount: string } | null;
    breakEven: string;
}

/** An arrow and a word each way, so neither colour nor shape has to explain itself. */
export default function Protection({ plan }: { plan: Plan }) {
    const { name, amount, price, loss, profit, breakEven } = plan;

    return (
        <section className="protection" aria-label={`${name}, profit and loss`}>
            <p>
                <b>{amount}</b> of {name} at {price}
            </p>
            <dl>
                <div>
                    <dt className="rose">
                        <Icon shape="rising" />
                        Profit
                    </dt>
                    <dd>
                        {profit ? (
                            <>
                                <b className="rose">{profit.amount}</b> if it rises to {profit.at}
                            </>
                        ) : (
                            'Not set. Nothing takes a gain.'
                        )}
                    </dd>
                </div>
                <div>
                    <dt className="fell">
                        <Icon shape="falling" />
                        Loss
                    </dt>
                    <dd>
                        <b className="fell">{loss.amount}</b> if it falls to {loss.at}
                    </dd>
                </div>
                <div>
                    <dt>
                        <Icon shape="calm" />
                        Break even
                    </dt>
                    <dd>At {breakEven}</dd>
                </div>
            </dl>
            <p className="note">Fees are included.</p>
        </section>
    );
}
