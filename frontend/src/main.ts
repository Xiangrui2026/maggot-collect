import { Component } from '@angular/core';
import { bootstrapApplication } from '@angular/platform-browser';

@Component({selector:'mc-root', template:'<h1>Maggot Collect</h1>'})
class App {}
bootstrapApplication(App).catch(console.error);
