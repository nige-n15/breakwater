import { useForm } from '@inertiajs/react';

export default function Login() {
    const form = useForm({ email: '', password: '', remember: true });

    return (
        <main className="page door">
            <b className="brand">Breakwater</b>
            <h1>Welcome back</h1>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    form.post('/login', { onFinish: () => form.reset('password') });
                }}
            >
                {form.errors.email && (
                    <p role="alert" className="problem">
                        {form.errors.email}
                    </p>
                )}
                <label>
                    Email
                    <input
                        type="email"
                        name="email"
                        autoComplete="username"
                        required
                        value={form.data.email}
                        onChange={(event) => form.setData('email', event.target.value)}
                    />
                </label>
                <label>
                    Password
                    <input
                        type="password"
                        name="password"
                        autoComplete="current-password"
                        required
                        value={form.data.password}
                        onChange={(event) => form.setData('password', event.target.value)}
                    />
                </label>
                <label className="tick">
                    <input
                        type="checkbox"
                        checked={form.data.remember}
                        onChange={(event) => form.setData('remember', event.target.checked)}
                    />
                    Keep me signed in
                </label>
                <button className="button" disabled={form.processing}>
                    {form.processing ? 'Signing in…' : 'Sign in'}
                </button>
            </form>
        </main>
    );
}
