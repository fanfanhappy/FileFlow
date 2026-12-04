import {createElement,type ComponentProps} from 'react';

// Keep native value/change, labels, keyboard and disabled-option behavior.
// The inert select button only makes the selected text shrink before the arrow.
export function Select({children,className='',multiple,size,...props}:ComponentProps<'select'>){
 return <select {...props} className={`ff-select ${className}`} multiple={multiple} size={size}>
  {!multiple&&(!size||size===1)&&<button type="button" className="ff-select-button">{createElement('selectedcontent')}</button>}
  {children}
 </select>;
}
