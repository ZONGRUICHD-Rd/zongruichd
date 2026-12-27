/** @type {import('tailwindcss').Config} */
module.exports = {
  content: ["./src/**/*.{astro,html,js,jsx,md,mdx,svelte,ts,tsx,vue,mjs}"],
  darkMode: "class", // allows toggling dark mode manually
  theme: {
    extend: {
      fontFamily: { sans: ["var(--sans)"], mono: ["var(--mono)"] },
    },
  },
  plugins: [require("@tailwindcss/typography")],
}
