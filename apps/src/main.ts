import './app.css'
import './workspace.css'
import './screens/chat.css'
import './dropdowns.css'
import { mount } from 'svelte'
import App from './App.svelte'

mount(App, { target: document.getElementById('app')! })
