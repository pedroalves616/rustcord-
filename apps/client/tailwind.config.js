/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{js,ts,jsx,tsx}'],
  theme: {
    extend: {
      colors: {
        discord: {
          rail: '#111214',
          sidebar: '#1a1b1e',
          userbar: '#141517',
          chat: '#222327',
          hover: '#2b2d31',
          active: '#35373c',
          input: '#313338',
          blurple: '#5865F2',
          blurpleHover: '#4752C4',
          green: '#23a55a',
          yellow: '#f0b232',
          red: '#f23f43',
          muted: '#949ba4',
          text: '#dbdee1',
        },
      },
      fontFamily: {
        sans: [
          'Inter',
          'gg sans',
          'ui-sans-serif',
          'system-ui',
          '-apple-system',
          'BlinkMacSystemFont',
          'Segoe UI',
          'Roboto',
          'sans-serif',
        ],
        mono: [
          'JetBrains Mono',
          'Fira Code',
          'Cascadia Code',
          'Consolas',
          'monospace',
        ],
      },
      keyframes: {
        bounceDot: {
          '0%, 80%, 100%': { transform: 'translateY(0)', opacity: '0.45' },
          '40%': { transform: 'translateY(-3px)', opacity: '1' },
        },
      },
      animation: {
        'bounce-dot-1': 'bounceDot 1.2s infinite ease-in-out 0s',
        'bounce-dot-2': 'bounceDot 1.2s infinite ease-in-out 0.2s',
        'bounce-dot-3': 'bounceDot 1.2s infinite ease-in-out 0.4s',
      },
    },
  },
  plugins: [],
};
