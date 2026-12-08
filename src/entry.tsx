import React from 'react';
import {createRoot} from 'react-dom/client';

const surface=(window as Window&{__FILEFLOW_SURFACE__?:string}).__FILEFLOW_SURFACE__;
const root=createRoot(document.getElementById('root')!);

if(surface==='dropzone'){
 void import('./DropzoneSurface').then(({DropzoneSurface})=>{
  root.render(<React.StrictMode><DropzoneSurface/></React.StrictMode>);
 });
}else{
 void import('./main').then(({App})=>{
  root.render(<React.StrictMode><App/></React.StrictMode>);
 });
}
