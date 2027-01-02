import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import Gate from './Gate';
import axios from 'axios';

// Dit au serveur que la demande vient de cette page : un autre site ne peut pas joindre cet en-tête.
axios.defaults.headers.common['X-Findarr'] = '1';

const root = ReactDOM.createRoot(document.getElementById('root'));
root.render(<Gate><App /></Gate>);
