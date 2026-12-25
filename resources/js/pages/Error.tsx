import { palette } from '../colours';

interface Props {
    error: { status: number; message: string };
}

const words: Record<number, string> = {
    403: 'Your account can look but not make changes.',
    404: "That page doesn't exist.",
    503: 'Breakwater is being updated. Try again in a minute.',
};

export default function ErrorPage({ error }: Props) {
    return (
        <main className="page door" style={palette()}>
            <h1>{words[error.status] ?? 'Something went wrong. Try again in a minute.'}</h1>
            <p>
                <a href="/">Back to your pots</a>
            </p>
        </main>
    );
}
